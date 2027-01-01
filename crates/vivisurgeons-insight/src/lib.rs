//! Vivisurgeon's Insight: Oracle text in, a typed ability tree out.
//!
//! A spike. Its question is how much of Magic a grammar can read into a tree
//! with no hole in it, and where the rest breaks; see README.md for the number.

pub mod ast;
pub mod backref;
pub mod binders;
pub mod corpus;
pub mod golden;
pub mod lex;
pub mod lint;
pub mod parse;
#[cfg(test)]
mod round_b142;
#[cfg(test)]
mod round_b143;
#[cfg(test)]
mod round_b144;
#[cfg(test)]
mod round_b145;
#[cfg(test)]
mod round_b146;
#[cfg(test)]
mod round_b147;
#[cfg(test)]
mod round_b149;
#[cfg(test)]
mod round_b150;
#[cfg(test)]
mod round_b151;
#[cfg(test)]
mod round_b152;
#[cfg(test)]
mod round_b153;
#[cfg(test)]
mod round_b154;
#[cfg(test)]
mod round_b155;
#[cfg(test)]
mod round_b156;
#[cfg(test)]
mod round_b157;
#[cfg(test)]
mod round_b158;
#[cfg(test)]
mod round_b159;
pub mod unparse;
pub mod vocab;
pub mod walk;

use ast::Ability;

/// One face of a card as Scryfall prints it.
pub struct Face<'a> {
    pub name: &'a str,
    pub type_line: &'a str,
    pub text: &'a str,
}

pub struct Line {
    /// The line as read, with the card's name as `~`.
    pub text: String,
    pub parsed: Result<Ability, Broke>,
    /// An instant or sorcery's paragraph after its first: the same spell's
    /// instructions, followed after the ones before (CR 608.2c), so it may
    /// open with "Then".
    pub continues: bool,
    /// The tree as the line's own words say it, where reading the card's
    /// other lines resolved it further (Swarming Goblins' "Create two of
    /// those tokens" under the row that describes them): the round trip
    /// says this.
    pub said: Option<Ability>,
}

/// Where a line stopped parsing: the words read and the word it could not.
pub struct Broke {
    pub read: String,
    pub at: String,
}

/// Every ability line on one face. A modal spell's bullets belong to the
/// "Choose one —" line above them. Every object a reference back points
/// at is bound, and the reference names its binder ([binders]).
pub fn read_face(face: &Face, card_name: &str) -> Vec<Line> {
    let mut read = read_face_bound(face, card_name);
    exiled_by_a_repeatable_link(&mut read);
    for l in &mut read {
        if let Ok(a) = &mut l.parsed {
            as_it_enters(a);
        }
        if let Some(a) = &mut l.said {
            as_it_enters(a);
        }
    }
    read
}

/// Xu-Ifit: "Return target creature card from your graveyard to the
/// battlefield. It's a Skeleton in addition to its other types and has no
/// abilities." and Admiral Brass's "… to the battlefield with a finality
/// counter on it. It has base power and toughness 4/4.": what the returned
/// permanent "is", "has" or lacks applies as it enters (CR 611.2e), so its
/// own enters triggers and replacements never see the abilities it lost or
/// the size it had ([as-it-enters]). A loss of the same object said right
/// after what it is folds into that `IsNow`; a size said of the moved object
/// right after the move is one. A typeless sized `Becomes` is only ever the
/// "has base power and toughness" spelling (the corpus's one "becomes …
/// with base power and toughness" says a type), and "becomes" would apply
/// after it enters. After binding, so "It's an Aura …. ~ loses all other
/// abilities" (Harold and Bob) is one object whichever way it was said.
fn as_it_enters(a: &mut Ability) {
    use ast::{Duration, Effect, Quant, Zone};
    fn enters(e: &Effect) -> Option<&Quant> {
        match e {
            Effect::Move {
                what,
                to: Zone::Battlefield,
                ..
            } => Some(&what.quant),
            Effect::EntersWith { effect, .. }
            | Effect::EntersAttacking { effect, .. }
            | Effect::EntersAttached { effect, .. } => enters(effect),
            _ => None,
        }
    }
    fn same_moved(moved: &Quant, what: &ast::Objects) -> bool {
        what.filter == ast::Filter::default()
            && match (moved, &what.quant) {
                (Quant::SelfRef, Quant::SelfRef) => true,
                (Quant::Introduced(i) | Quant::Bound(i), Quant::Bound(j)) => i == j,
                _ => false,
            }
    }
    fn list(v: &mut Vec<Effect>) {
        let mut i = 1;
        while i < v.len() {
            let (before, after) = v.split_at_mut(i);
            match (&mut before[i - 1], &after[0]) {
                (
                    Effect::IsNow { what, loses, .. },
                    Effect::Loses {
                        what: w,
                        lost,
                        dur: Duration::Permanent,
                    },
                ) if what == w => {
                    loses.extend(lost.iter().cloned());
                    v.remove(i);
                }
                // Retched Wretch: "return it to the battlefield … and it
                // loses all abilities", the loss said straight after the
                // move with no "it's" between.
                (
                    prev,
                    Effect::Loses {
                        what,
                        lost,
                        dur: Duration::Permanent,
                    },
                ) if enters(prev).is_some_and(|m| same_moved(m, what)) => {
                    let is = Effect::IsNow {
                        what: what.clone(),
                        types: vec![],
                        keeps: ast::Keeps::OtherTypes,
                        pt: None,
                        gains: vec![],
                        abilities: vec![],
                        loses: lost.clone(),
                    };
                    v[i] = is;
                    i += 1;
                }
                (
                    prev,
                    Effect::Becomes {
                        what,
                        pt: Some(pt),
                        types,
                        gains,
                        keeps,
                        dur: Duration::Permanent,
                    },
                ) if types.is_empty()
                    && gains.is_empty()
                    && enters(prev).is_some_and(|m| same_moved(m, what)) =>
                {
                    let is = Effect::IsNow {
                        what: what.clone(),
                        types: vec![],
                        keeps: keeps.clone(),
                        pt: Some(*pt),
                        gains: vec![],
                        abilities: vec![],
                        loses: vec![],
                    };
                    v[i] = is;
                    i += 1;
                }
                _ => i += 1,
            }
        }
        for e in v.iter_mut() {
            match e {
                Effect::May { then, .. }
                | Effect::IfYouDo(then)
                | Effect::IfYouDont(then)
                | Effect::WhenYouDo(then)
                | Effect::WhenYouDoIf { then, .. }
                | Effect::If { then, .. }
                | Effect::Otherwise(then)
                | Effect::Delayed { then, .. } => list(then),
                _ => {}
            }
        }
    }
    match a {
        Ability::Let { ability, .. }
        | Ability::Labelled { ability, .. }
        | Ability::Where { ability, .. } => as_it_enters(ability),
        _ => {
            if let Some(es) = a.effects_mut() {
                list(es);
            }
        }
    }
}

/// `read_face` as binding leaves it, before the card-level passes that
/// read bound references: what `tests/backref.rs` checks binding against.
pub fn read_face_bound(face: &Face, card_name: &str) -> Vec<Line> {
    let mut read = read_face_pointers(face, card_name);
    binders::bind(&mut read, face.type_line);
    read
}

/// "When this creature leaves the battlefield, return the exiled card to
/// the battlefield under its owner's control" (Oblivion Ring), "{T}:
/// Return the exiled card to its owner's hand" (Ugin's Labyrinth): the
/// card a trigger or an activated ability exiled, returned by another
/// trigger or activated ability, is every card exiled with this object
/// (CR 607.2a), since the exiling ability can resolve more than once
/// (a copied trigger, Panharmonicon). Ugin's Labyrinth's ruling: "its last
/// ability will return all such cards to their owners' hands". So a return
/// of `LinkedBound` "the exiled card(s)" whose linked line is a trigger or
/// activated ability is `All` cards `ExiledWith(SelfRef)`, each under its
/// own owner's control ([exiled-with-it], b125). A die row or a spell's
/// later paragraph is one resolution of its ability, and keeps the
/// reference. The round trip says the line as printed.
///
/// Not only a return: "the exiled card" said of such a link is every card
/// exiled with this object wherever it stands, for its colors (Chrome Mox),
/// its name (Ixalan's Binding), its power (Drach'Nyen's ruling: "X is the
/// total power of the exiled cards") or a copy of it (Isochron Scepter).
/// The exiling line repeats when it is a trigger or an activated ability
/// however it is written: a chapter ability (CR 715.2; The Measure of a
/// Man's ruling, "its third chapter ability will return all of the exiled
/// cards"), a loyalty ability, hideaway (CR 702.75a, a triggered ability),
/// or a trigger whose X is fixed as it triggers (Aurelia's Vindicator).
/// The referring line may be any but a die row, which is one resolution of
/// the ability that rolled. A line that says "the exiled card's owner"
/// (Skyclave Apparition) runs once per owner (`per_owner`). A line that
/// says "it" of the exiled card too (Summoner's Egg's "If it's a creature
/// card, put it onto the battlefield") says it of the same cards, and its
/// "if it's a creature card" is if at least one is (The Creation of
/// Avacyn's rulings; b127).
fn exiled_by_a_repeatable_link(lines: &mut [Line]) {
    use ast::{Effect, Filter, Marked, Noun, Objects, Player, Post, Quant};
    use walk::{Visitor, Walk};
    fn repeatable(a: &Ability) -> bool {
        match a {
            Ability::Let { ability, .. }
            | Ability::Labelled { ability, .. }
            | Ability::Where { ability, .. }
            | Ability::Station { ability, .. }
            | Ability::Harnessed(ability)
            | Ability::KeywordOn { ability, .. } => repeatable(ability),
            Ability::Triggered { .. }
            | Ability::Activated { .. }
            | Ability::Loyalty { .. }
            | Ability::Chapter { .. } => true,
            Ability::Keywords(ks) => ks.iter().any(|k| k.name == "hideaway"),
            _ => false,
        }
    }
    let reps: Vec<bool> = lines
        .iter()
        .map(|l| l.parsed.as_ref().is_ok_and(repeatable))
        .collect();
    // One linked line's binders: "the exiled cards" of The Spot's two
    // targets is a `Bounds` of both.
    fn linked_line(q: &Quant) -> Option<u8> {
        match q {
            Quant::LinkedBound { line, .. } => Some(*line),
            Quant::Bounds(ps) => {
                let mut lines = ps.iter().map(|p| match p {
                    ast::Pointer::LinkedBound { line, .. } => Some(*line),
                    _ => None,
                });
                let first = lines.next()??;
                lines.all(|l| l == Some(first)).then_some(first)
            }
            _ => None,
        }
    }
    struct Exiled<'a> {
        reps: &'a [bool],
        here: usize,
        changed: bool,
        /// "the exiled card's owner" outside a Move's "under its owner's
        /// control": the line runs once per owner (`per_owner`).
        owner: bool,
        /// The repeatable line this line says "the exiled card" of, found
        /// by a first walk: only then is its "it" into that line the
        /// exiled cards too, and not a token or a returned creature the
        /// same line made (Dance of Many, Diabolic Servitude).
        said: Option<u8>,
        seen: Option<u8>,
    }
    impl Exiled<'_> {
        /// The repeatable line "the exiled card(s)" links to.
        fn link(&self, o: &Objects) -> Option<u8> {
            let line = linked_line(&o.quant)?;
            let exiled = o.filter.kind == Some(Noun::Card)
                && o.filter.alts.is_empty()
                && o.filter.or.is_none()
                && o.filter.posts == [Post::Marked(Marked::Exiled)];
            let at = line as usize;
            (exiled && at != self.here && self.reps.get(at).copied().unwrap_or(false))
                .then_some(line)
        }
        /// Any reference into a repeatable line other than this one, "it"
        /// of the exiled card too; or one the resolver could not bind,
        /// "the exiled card" whose exiling line did not parse (Wormfang
        /// Drake), which is every card exiled with it all the same.
        fn refers_into(&self, o: &Objects) -> bool {
            let linked = linked_line(&o.quant).is_some_and(|l| Some(l) == self.said);
            let unbound = matches!(o.quant, Quant::Unresolved(ast::Hint::Linked))
                && o.filter.kind == Some(Noun::Card)
                && o.filter.alts.is_empty()
                && o.filter.or.is_none()
                && o.filter.posts == [Post::ExiledWith(Box::new(ast::self_ref()))];
            linked || unbound
        }
    }
    impl Visitor for Exiled<'_> {
        fn enter(&mut self, o: &mut Objects) -> bool {
            // "If it's a creature card, put it onto the battlefield" after
            // "turn the exiled card face up": the "it" is the same cards,
            // every card exiled with this object.
            let link = self.link(o);
            if link.is_none() && !self.refers_into(o) {
                return true;
            }
            self.seen = self.seen.or(link);
            *o = exiled_with_it(vec![]);
            self.changed = true;
            false
        }
        fn condition(&mut self, c: &mut ast::Condition) {
            // "If it's a creature card" of every card exiled with it: if at
            // least one of them is (The Creation of Avacyn's ruling).
            if let ast::Condition::Is { what, .. } = c {
                if self.refers_into(what) {
                    *what = exiled_with_it(vec![]);
                    what.quant = Quant::AtLeast(ast::Amount::N(1));
                    self.changed = true;
                }
            }
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn player(&mut self, p: &mut Player) {
            if let Player::OwnerOf(o) = p {
                if self.link(o).is_some() {
                    self.owner = true;
                }
            }
        }
        fn effect(&mut self, e: &mut Effect) {
            // Before its parts, so "under its owner's control" is each
            // card's own owner by the time the walk reaches the player.
            let Effect::Move {
                what,
                under: Some(Player::OwnerOf(o)),
                ..
            } = e
            else {
                return;
            };
            if let (Some(line), Some(owner)) = (self.link(what), linked_line(&o.quant)) {
                if line == owner {
                    o.quant = Quant::Itself;
                }
            }
            // "return the exiled card to the battlefield under its owner's
            // control" (Wormfang Drake) whose exiling line did not parse:
            // the "its" read as this card, but is each exiled card's.
            if matches!(what.quant, Quant::Unresolved(_))
                && self.refers_into(what)
                && **o == ast::self_ref()
            {
                o.quant = Quant::Itself;
            }
        }
    }
    /// What the exiled cards' "it" then says of each of them, once the
    /// references are every card exiled with this object.
    struct EachExiled;
    impl Visitor for EachExiled {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn effect_done(&mut self, e: &mut Effect) {
            let every = exiled_with_it(vec![]);
            let Effect::If { cond, then, .. } = e else {
                return;
            };
            let [Effect::Move { what, .. }] = then.as_slice() else {
                return;
            };
            if *what != every {
                return;
            }
            match cond {
                // "If it's a creature card, put it onto the battlefield under
                // your control" (Summoner's Egg, Clone Shell): each exiled
                // card that is one. Summoner's Egg's ruling: "If the card is
                // not a creature card when it's turned face up, it remains
                // exiled face up." Not under a `may`: The Creation of
                // Avacyn's choice is all or none once one is a creature.
                ast::Condition::Is { what: w, filter: f }
                    if *w == exiled_with_it_at_least_one()
                        && matches!(f.kind, None | Some(Noun::Card))
                        && f.posts.is_empty()
                        && f.or.is_none()
                        && !f.alts.is_empty() =>
                {
                    let alts = f.alts.clone();
                    let Some(mut m) = then.pop() else { return };
                    if let Effect::Move { what, .. } = &mut m {
                        what.filter.alts = alts;
                    }
                    *e = m;
                }
                // "If you don't put it onto the battlefield, put it into its
                // owner's hand" (The Creation of Avacyn): a card put onto the
                // battlefield is no longer exiled, so every card still exiled
                // with it goes, whatever was chosen. Its ruling: "Regardless
                // of what you choose, any remaining exiled cards will be put
                // into their owners' hands."
                ast::Condition::Not(c)
                    if matches!(&**c, ast::Condition::ThisWay(ev)
                        if matches!(&**ev, ast::Event::Puts { what: p, .. } if *p == every)) =>
                {
                    if let Some(m) = then.pop() {
                        *e = m;
                    }
                }
                _ => {}
            }
        }
    }
    fn exiled_with_it_at_least_one() -> Objects {
        let mut o = exiled_with_it(vec![]);
        o.quant = Quant::AtLeast(ast::Amount::N(1));
        o
    }
    for (i, l) in lines.iter_mut().enumerate() {
        let Ok(a) = &mut l.parsed else { continue };
        if matches!(a, Ability::DieRow { .. }) {
            continue;
        }
        let new = |said| Exiled {
            reps: &reps,
            here: i,
            changed: false,
            owner: false,
            said,
            seen: None,
        };
        let before = a.clone();
        let mut probe = new(None);
        a.clone().walk(&mut probe);
        let mut v = new(probe.seen);
        a.walk(&mut v);
        if v.owner {
            *a = before.clone();
        } else if v.changed {
            a.walk(&mut EachExiled);
            l.said.get_or_insert(before);
            continue;
        }
        if v.owner && per_owner(a, &reps, i, probe.seen) {
            l.said.get_or_insert(before);
        }
    }
    /// "When this creature leaves the battlefield, the exiled card's owner
    /// creates an X/X blue Illusion creature token, where X is the mana
    /// value of the exiled card" (Skyclave Apparition): once per player who
    /// owns one or more of the cards exiled with it, each saying their own
    /// cards. Skyclave Apparition's ruling: "If Skyclave Apparition's first
    /// ability exiled more than one card owned by a single player, that
    /// player creates a token with power and toughness equal to the sum of
    /// those cards' mana values"; Unidentified Hovership's: "each player
    /// who owns one or more of the exiled cards manifests dread". So the
    /// ability's effects run in a `ForEach` over those players, and the
    /// owner is `That`. What that player acts on is that player's own
    /// exiled cards (Spell Queller's cast), but an amount is all of them:
    /// the ruling's second sentence, "If the first ability exiled cards
    /// owned by more than one player, each of those players creates a
    /// token with power and toughness equal to the sum of the mana values
    /// of all cards exiled by the first ability."
    fn per_owner(a: &mut Ability, reps: &[bool], here: usize, said: Option<u8>) -> bool {
        /// The rewrite, and how many amounts the walk is inside.
        struct Owner<'a>(Exiled<'a>, usize);
        impl Visitor for Owner<'_> {
            fn enter(&mut self, o: &mut Objects) -> bool {
                // "the exiled card's owner may cast it" (Spell Queller):
                // the "it" is that player's exiled cards too.
                if self.0.link(o).is_none() && !self.0.refers_into(o) {
                    return true;
                }
                let mine = if self.1 == 0 {
                    vec![Post::Owner(Player::That)]
                } else {
                    vec![]
                };
                *o = exiled_with_it(mine);
                false
            }
            fn amount(&mut self, _: &mut ast::Amount) {
                self.1 += 1;
            }
            fn amount_done(&mut self, _: &mut ast::Amount) {
                self.1 -= 1;
            }
            fn ability(&mut self, _: &mut Ability) -> bool {
                true
            }
            fn player(&mut self, p: &mut Player) {
                if let Player::OwnerOf(o) = p {
                    if self.0.link(o).is_some() {
                        *p = Player::That;
                    }
                }
            }
        }
        let Some(es) = a.effects_mut() else {
            return false;
        };
        let mut then = std::mem::take(es);
        let mut v = Owner(
            Exiled {
                reps,
                here,
                changed: false,
                owner: false,
                said,
                seen: None,
            },
            0,
        );
        for e in &mut then {
            e.walk(&mut v);
        }
        es.push(Effect::ForEach {
            order: ast::ClauseOrder::Leading,
            each: Objects {
                quant: Quant::Plural,
                filter: Filter {
                    kind: Some(Noun::Player),
                    posts: vec![Post::WhoOwns(Box::new(exiled_with_it(vec![])))],
                    ..Filter::default()
                },
            },
            then,
        });
        true
    }
}

/// Every card exiled with this object (CR 607.2a), with `more` posts.
fn exiled_with_it(more: Vec<ast::Post>) -> ast::Objects {
    use ast::{Filter, Noun, Objects, Post, Quant};
    let mut posts = vec![Post::ExiledWith(Box::new(Objects {
        quant: Quant::SelfRef,
        filter: Filter::default(),
    }))];
    posts.extend(more);
    Objects {
        quant: Quant::All,
        filter: Filter {
            kind: Some(Noun::Card),
            posts,
            ..Filter::default()
        },
    }
}

/// `read_face` with each reference a pointer counted back over the
/// objects introduced before it ([backref]), the step before binders:
/// what `tests/backref.rs` checks the pointers of.
pub fn read_face_pointers(face: &Face, card_name: &str) -> Vec<Line> {
    let mut read = read_face_unresolved(face, card_name);
    backref::resolve(&mut read, face.type_line);
    // After resolving, so the X's "its" has named its object, and before
    // binding, so the `Let` stands inside ([where-x-binds]).
    for l in &mut read {
        if let Ok(a) = &mut l.parsed {
            ast::where_over_targets(a);
        }
        if let Some(a) = &mut l.said {
            ast::where_over_targets(a);
        }
    }
    read
}

/// `read_face` before its references are pointers: what `insight`'s
/// backref report reads to say how each one resolved.
pub fn read_face_unresolved(face: &Face, card_name: &str) -> Vec<Line> {
    let legendary = face.type_line.contains("Legendary");
    let spell = face.type_line.contains("Instant") || face.type_line.contains("Sorcery");
    let marked = lex::mark_self(face.text, &[face.name, card_name], legendary);
    // "Gideon the Oathless" is "Gideon" in its own text (CR 201.5c): a
    // planeswalker whose name starts with its own subtype is called by it.
    // Only planeswalkers: "Sliver Queen" says "Sliver creature token" of
    // the type. And not before "'s": Nissa Revane names "Nissa's Chosen".
    let short = (face.type_line.contains("Planeswalker") && !face.name.contains(','))
        .then(|| {
            let first = face.name.split(' ').next()?;
            let subtypes = face.type_line.split_once('—')?.1;
            (first != face.name && subtypes.split_whitespace().any(|s| s == first)).then_some(first)
        })
        .flatten()
        // "Zurgo can't block creatures with power 2 or greater" (Zurgo
        // Bellstriker): a legendary card is called by its first name, a
        // word that names no type at all (CR 201.5c): Dragon Cultist's
        // "Dragon creature token" is the subtype, though its own type line
        // has no Dragon. A planeswalker only by the rule above. Not where
        // it starts another name: Marit Lage's Slumber creates "Marit Lage".
        .or_else(|| {
            let first = face.name.split(' ').next()?;
            let v = crate::vocab::vocab();
            let lower = first.to_lowercase();
            let names_a_type = v.subtypes.contains(&lower)
                || v.card_types.contains(&lower)
                || v.supertypes.contains(&lower);
            let starts_other = marked.match_indices(first).any(|(i, _)| {
                let mut rest = marked[i + first.len()..].chars();
                rest.next() == Some(' ') && rest.next().is_some_and(char::is_uppercase)
            });
            (legendary
                && !face.type_line.contains("Planeswalker")
                && !face.name.contains(',')
                && first != face.name
                && first.chars().next().is_some_and(char::is_uppercase)
                && !["The", "A", "An"].contains(&first)
                && !face.type_line.split_whitespace().any(|w| w == first)
                && !names_a_type
                && !starts_other)
                .then_some(first)
        });
    let marked = match short {
        Some(first) => lex::mark_short_name(&marked, first),
        None => marked,
    };
    let marked = lex::mark_token_names(&marked);
    let mut lines: Vec<String> = Vec::new();
    for l in marked.lines() {
        match lines.last_mut() {
            Some(prev) if l.starts_with('•') => {
                prev.push('\n');
                prev.push_str(l);
            }
            _ => lines.push(l.to_string()),
        }
    }
    let mut read: Vec<Line> = lines
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        // A line of nothing but reminder text says nothing to read.
        .filter(|l| !lex::lex(&l.replace('\u{E000}', "~")).is_empty())
        .enumerate()
        .map(|(i, l)| {
            let toks = lex::lex(&l);
            let text = l.replace('\u{E000}', "~");
            let continues = spell && i > 0;
            // [gendered-pronoun]: a line that breaks is read again with its
            // gendered pronouns said as the card's name, so no line that
            // reads as printed moves.
            let parsed = parse::parse_line(&toks, face.name, spell, continues).or_else(|at| {
                let named = lex::gendered(toks.clone());
                match named != toks {
                    true => parse::parse_line(&named, face.name, spell, continues).map_err(|_| at),
                    false => Err(at),
                }
            });
            let parsed = parsed.map_err(|at| Broke {
                read: toks[..at.min(toks.len())]
                    .iter()
                    .map(show)
                    .collect::<Vec<_>>()
                    .join(" "),
                at: toks.get(at).map(show).unwrap_or_else(|| "<end>".into()),
            });
            Line {
                text,
                parsed,
                continues,
                said: None,
            }
        })
        .collect();
    those_tokens(&mut read);
    listed_across_paragraphs(&mut read);
    whose_turn_player(&mut read);
    other_targets(&mut read);
    another_than_attached(&mut read, face.type_line);
    // A die's "15+ |" row is no station symbol, on a permanent too.
    if !spell && !face.text.to_lowercase().contains("roll a d") {
        station_striations(&mut read);
    }
    printed_names(&mut read, face.name);
    read
}

/// [printed-name-case]: a name the grammar reads ("a token named Cadet",
/// "a creature named Hanweir Garrison", "Partner with Pir, Imaginative
/// Rascal", "meld them into …") is a string the game compares (CR 111.4,
/// CR 201.2), and the lexer folds every word, so each is given back its
/// printed case from the line's own text once every pass that compares
/// names by lexed words has run. A name the text doesn't hold as it was
/// read stays as read.
fn printed_names(lines: &mut [Line], face_name: &str) {
    use ast::{Effect, Keyword, KeywordParam, MeldInto, Objects, Post, Static};
    use walk::{Visitor, Walk};

    struct Cased<'a>(&'a [char]);
    impl Cased<'_> {
        fn fix(&self, name: &mut String) {
            if let Some(found) = printed_case(self.0, name) {
                *name = found;
            }
        }
        fn posts(&self, ps: &mut [Post]) {
            for p in ps {
                match p {
                    Post::NamedCard(n) => self.fix(n),
                    Post::Not(q) => self.posts(std::slice::from_mut(&mut **q)),
                    _ => {}
                }
            }
        }
    }
    impl Visitor for Cased<'_> {
        fn enter(&mut self, o: &mut Objects) -> bool {
            let mut f = Some(&mut o.filter);
            while let Some(filter) = f {
                self.posts(&mut filter.posts);
                f = filter.or.as_deref_mut();
            }
            true
        }
        fn ability(&mut self, a: &mut Ability) -> bool {
            if let Ability::Keywords(ks) = a {
                for Keyword { param, .. } in ks {
                    if let Some(KeywordParam::PartnerWith(n)) = param {
                        self.fix(n);
                    }
                }
            }
            true
        }
        fn effect(&mut self, e: &mut Effect) {
            match e {
                Effect::CreateNamed { name, .. } => self.fix(name),
                Effect::CreateAttached {
                    name: Some(name), ..
                } => self.fix(name),
                Effect::Meld {
                    into: MeldInto::Named(name) | MeldInto::ShortNameAnd(name),
                    ..
                } => self.fix(name),
                _ => {}
            }
        }
        fn statik(&mut self, s: &mut Static) {
            if let Static::IsNamed { name, .. } = s {
                self.fix(name);
            }
        }
    }

    // The card's own short name is `~` in the line and its words in a
    // token's name ([token-named-after-self]).
    let short = face_name.split_once(',').map_or(face_name, |(s, _)| s);
    for l in lines {
        let text: Vec<char> = l.text.replace('~', short).chars().collect();
        let mut v = Cased(&text);
        if let Ok(a) = &mut l.parsed {
            a.walk(&mut v);
        }
        if let Some(a) = &mut l.said {
            a.walk(&mut v);
        }
    }
}

/// `name`, lexed lower case, as `text` prints it: a run of characters, at
/// word boundaries, that folds to it, the first capitalised one if any. A
/// name is printed capitalised, so "put a coil counter on it, then create
/// … a token named Coil" names "Coil", not the counter's word.
fn printed_case(text: &[char], name: &str) -> Option<String> {
    let fold = |c: char| match c {
        '’' => '\'',
        c => c.to_lowercase().next().unwrap_or(c),
    };
    let want: Vec<char> = name.chars().collect();
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let found: Vec<usize> = (0..text.len().checked_sub(want.len())? + 1)
        .filter(|&i| {
            (i == 0 || !word(text.get(i - 1)))
                && !word(text.get(i + want.len()))
                && text[i..i + want.len()]
                    .iter()
                    .zip(&want)
                    .all(|(&a, &b)| fold(a) == b)
        })
        .collect();
    let i = found
        .iter()
        .copied()
        .find(|&i| text[i].is_uppercase())
        .or(found.first().copied())?;
    Some(
        text[i..i + want.len()]
            .iter()
            .map(|&c| if c == '’' { '\'' } else { c })
            .collect(),
    )
}

/// The threshold of a line that opens with a station symbol, "6+ | …".
fn station_symbol(text: &str) -> Option<u32> {
    let (n, rest) = text.split_once("+ |")?;
    n.parse().ok().filter(|_| !rest.is_empty())
}

/// "6+ | Flying / Whenever ~ attacks, up to seven target attacking
/// creatures gain flying until end of turn." (Shuttlecraft Galileo):
/// every ability printed in a station symbol's striation is part of its
/// static ability (CR 722.2), and Oracle text prints the striation's
/// abilities after the first on the lines below the symbol, up to the
/// next one. Each such line is the symbol's `Station` with the
/// threshold of the nearest symbol above it ([station-striation]). The
/// striations close the text box, so nothing after the first symbol is
/// outside one. The round trip says the line as printed, without the
/// symbol.
fn station_striations(lines: &mut [Line]) {
    let mut at = None;
    for l in lines {
        if let Some(n) = station_symbol(&l.text) {
            at = Some(n);
            continue;
        }
        let (Some(at_least), Ok(a)) = (at, &mut l.parsed) else {
            continue;
        };
        let inner = a.clone();
        l.said.get_or_insert_with(|| inner.clone());
        *a = Ability::Station {
            at_least,
            ability: Box::new(inner),
        };
    }
}

/// "At the beginning of the upkeep of enchanted creature's controller, this
/// Aura deals damage equal to that creature's power to that player unless
/// they sacrifice another creature of their choice" (Unnatural Hunger): an
/// Aura or Equipment is never a creature, so "another" can't mean other
/// than the source; it is other than the creature the card is attached to,
/// `One` with `Adj::OtherThan` as for any other object "another" excludes
/// ([another-than-attached]). Only a kind the card's own type line lacks
/// (an Equipment creature's "another creature" is other than itself), and
/// never in a quoted ability, whose "another" is other than the creature
/// that has it (Necrosynthesis). "Other" (`State(Other)`) is the same:
/// "Other creatures you control get -1/-1" (Vampirism) is other than the
/// enchanted creature, named as such where the line says no attached
/// permanent for a reference to bind, and "each other creature defending
/// player controls" after the equipped creature dealt damage to a
/// blocker (Kusari-Gama) is other than the object the trigger said.
fn another_than_attached(lines: &mut [Line], type_line: &str) {
    use ast::{Adj, Filter, Hint, Objects, Quant, State};
    use walk::{Visitor, Walk};
    let attached = if type_line.contains("Aura") {
        Quant::Enchanted
    } else if type_line.contains("Equipment") {
        Quant::Equipped
    } else {
        return;
    };
    let own = type_line
        .split('—')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    fn kinds(f: &Filter) -> Option<Vec<&str>> {
        f.alts
            .iter()
            .map(|alt| match &alt[..] {
                [Adj::Type(t)] => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }
    // The attached object's words, said at the top of the ability.
    struct Find(Quant, Option<Filter>, usize);
    impl Visitor for Find {
        fn ability(&mut self, _: &mut Ability) -> bool {
            self.2 += 1;
            self.2 == 1
        }
        fn enter(&mut self, o: &mut Objects) -> bool {
            if o.quant == self.0 && self.1.is_none() {
                self.1 = Some(o.filter.clone());
            }
            true
        }
    }
    // Only once the attached permanent is said: "{2}, Sacrifice another
    // creature: Equipped creature gets …" names nothing before the cost
    // for "another" to be other than.
    struct Fix<'a>(Filter, &'a str, usize, Quant, bool, bool);
    impl Visitor for Fix<'_> {
        fn ability(&mut self, _: &mut Ability) -> bool {
            self.2 += 1;
            self.2 == 1
        }
        fn enter(&mut self, o: &mut Objects) -> bool {
            if o.quant == self.3 {
                self.4 = true;
            }
            // "other creatures": the alt's other words are card types.
            let theirs = kinds(&self.0).unwrap_or_default();
            for alt in &mut o.filter.alts {
                let Some(at) = alt.iter().position(|a| *a == Adj::State(State::Other)) else {
                    continue;
                };
                let mine: Option<Vec<&str>> = alt
                    .iter()
                    .filter(|a| **a != Adj::State(State::Other))
                    .map(|a| match a {
                        Adj::Type(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                let Some(mine) = mine else { continue };
                if mine.is_empty()
                    || mine.iter().any(|t| self.1.contains(t))
                    || !mine.iter().any(|t| theirs.contains(t))
                {
                    continue;
                }
                // In a trigger that said the attached permanent, the other
                // object its event names (Kusari-Gama's blocker).
                let than = if self.4 {
                    Objects {
                        quant: Quant::Unresolved(if self.5 {
                            Hint::Triggering
                        } else {
                            Hint::Antecedent
                        }),
                        filter: Filter::default(),
                    }
                } else {
                    Objects {
                        quant: self.3.clone(),
                        filter: self.0.clone(),
                    }
                };
                alt.remove(at);
                alt.insert(0, Adj::OtherThan(Box::new(than)));
            }
            if o.quant != Quant::Another || !self.4 {
                return true;
            }
            let (Some(mine), Some(theirs)) = (kinds(&o.filter), kinds(&self.0)) else {
                return true;
            };
            if !mine.is_empty()
                && mine.iter().all(|t| !self.1.contains(t))
                && mine.iter().any(|t| theirs.contains(t))
            {
                o.quant = Quant::One;
                let it = Objects {
                    quant: Quant::Unresolved(Hint::Antecedent),
                    filter: Filter::default(),
                };
                for alt in &mut o.filter.alts {
                    alt.insert(0, Adj::OtherThan(Box::new(it.clone())));
                }
            }
            true
        }
    }
    // The attached permanent's words, from any line of the face.
    let mut find = Find(attached.clone(), None, 0);
    for l in lines.iter_mut() {
        if let Ok(a) = &mut l.parsed {
            find.2 = 0;
            a.walk(&mut find);
        }
    }
    let Some(filter) = find.1 else { return };
    for l in lines.iter_mut() {
        let Ok(a) = &mut l.parsed else { continue };
        let trigger = matches!(a, Ability::Triggered { .. });
        a.walk(&mut Fix(
            filter.clone(),
            &own,
            0,
            attached.clone(),
            false,
            trigger,
        ));
    }
}

/// "Cast this spell only during an opponent's turn. / Tap target creature
/// that player controls. That creature deals damage equal to its power to
/// the player." (Delirium): a "that player" or "the player" no line before
/// introduces is the opponent the cast restriction names, the player whose
/// turn it is when the spell resolves (CR 102.1, the active player), since
/// the spell can be cast only then and resolves in that turn
/// ([whose-turn-player]). Only a spell whose restriction is that window
/// alone, and only a line that names no other player but you.
fn whose_turn_player(lines: &mut [Line]) {
    use ast::{Condition, Effect, Hint, Limit, Noun, Player, Quant, Recipient, Static};
    use walk::{Visitor, Walk};
    let restricted = lines.iter().any(|l| {
        matches!(&l.parsed, Ok(Ability::Static(v)) if v.iter().any(|s| matches!(
            s,
            Static::CastOnly(limits) if limits == &[Limit::OnlyIf(Condition::OpponentsTurn)]
        )))
    });
    if !restricted {
        return;
    }
    struct Players {
        other: bool,
        rewrite: bool,
        changed: bool,
    }
    impl Visitor for Players {
        fn enter(&mut self, _: &mut ast::Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn player(&mut self, p: &mut Player) {
            match p {
                Player::You => {}
                Player::That if self.rewrite => {
                    *p = Player::Active;
                    self.changed = true;
                }
                Player::That => {}
                _ => self.other = true,
            }
        }
        fn effect(&mut self, e: &mut Effect) {
            if !self.rewrite {
                return;
            }
            if let Effect::Damage { to, .. } = e {
                for r in to.iter_mut() {
                    if matches!(r, Recipient::Objects(o)
                        if o.quant == Quant::Unresolved(Hint::Antecedent)
                            && o.filter.kind == Some(Noun::Player)
                            && o.filter.alts.is_empty()
                            && o.filter.posts.is_empty())
                    {
                        *r = Recipient::Player(Player::Active);
                        self.changed = true;
                    }
                }
            }
        }
    }
    for l in lines.iter_mut() {
        let Ok(a) = &mut l.parsed else { continue };
        let mut look = Players {
            other: false,
            rewrite: false,
            changed: false,
        };
        a.clone().walk(&mut look);
        if look.other {
            continue;
        }
        let before = a.clone();
        let mut v = Players {
            other: false,
            rewrite: true,
            changed: false,
        };
        a.walk(&mut v);
        if v.changed && l.said.is_none() {
            l.said = Some(before);
        }
    }
}

/// "Return target card from your graveyard to your hand. Put up to one other
/// target card from your graveyard on top of your library. … / Adamant — …
/// instead return those cards to your hand" (Once and Future): a plural
/// "those <type>s" in a later paragraph of a spell, after two or more
/// targets in its paragraphs before, is every one of those targets
/// ([listed-objects]), as the parser already reads it within one paragraph
/// (`targets_in_mode`). A paragraph is parsed alone, so the count is made
/// here, over the words of the paragraphs before.
fn listed_across_paragraphs(lines: &mut [Line]) {
    use ast::{Adj, Hint, Noun, Objects, Quant};
    use walk::{Visitor, Walk};
    struct Listed(Filter);
    use ast::Filter;
    impl Visitor for Listed {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if o.quant == Quant::Unresolved(Hint::Antecedent) && o.filter == self.0 {
                o.quant = Quant::Unresolved(Hint::Listed);
            }
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
    }
    let words = |t: &str| -> Vec<String> {
        t.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    for i in 1..lines.len() {
        if !lines[i].continues {
            continue;
        }
        let targets: usize = lines[..i]
            .iter()
            .map(|l| words(&l.text).iter().filter(|w| *w == "target").count())
            .sum();
        let here = words(&lines[i].text);
        if targets < 2 || here.iter().any(|w| w == "target") {
            continue;
        }
        let nouns: Vec<Filter> = here
            .windows(2)
            .filter(|w| w[0] == "those")
            .filter_map(|w| match w[1].as_str() {
                "cards" => Some(Filter {
                    kind: Some(Noun::Card),
                    ..Filter::default()
                }),
                n @ ("creatures" | "permanents" | "artifacts" | "lands" | "enchantments") => {
                    Some(Filter {
                        alts: vec![vec![Adj::Type(n.trim_end_matches('s').to_string())]],
                        ..Filter::default()
                    })
                }
                _ => None,
            })
            .collect();
        if let Ok(a) = &mut lines[i].parsed {
            for f in nouns {
                a.walk(&mut Listed(f));
            }
        }
    }
}

/// "Create two of those tokens" where no tokens were made to be "those":
/// the tokens a row above described (Swarming Goblins' "1—9 | Create a 1/1
/// red Goblin creature token. / 10—19 | Create two of those tokens."), the
/// paragraph before (Gather the Townsfolk), or the branch not taken (Brood
/// Birthing's "Otherwise, create one of those tokens"), or a creation an
/// "instead" replaced (Conqueror's Pledge's "If this spell was kicked, create
/// twelve of those tokens instead", CR 614.1a). It is a `Create` of that
/// description ([those-tokens-described]).
fn those_tokens(lines: &mut [Line]) {
    use ast::{Actor, Effect, Hint, Noun, Objects, Player, Quant, Token};
    use walk::{Visitor, Walk};
    struct Those {
        last: Option<Token>,
        // The token this line created, for an "instead" that replaces it.
        here: Option<Token>,
        // Or the copy it created ("create five of those tokens instead",
        // Rite of Replication, Runo Stromkirk).
        here_copy: Option<Effect>,
        instead: usize,
        changed: bool,
    }
    impl Visitor for Those {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn effect(&mut self, e: &mut Effect) {
            match e {
                Effect::Create {
                    who: Player::You,
                    token,
                    ..
                } => {
                    self.last = Some(token.clone());
                    self.here = Some(token.clone());
                    self.here_copy = None;
                }
                Effect::CreateCopy { .. } => {
                    self.here = None;
                    self.here_copy = Some(e.clone());
                }
                Effect::Instead { .. } => self.instead += 1,
                Effect::CreateThose {
                    by: Actor::Player(Player::You),
                    n,
                    those,
                } if self.instead > 0
                    && (those.quant == Quant::Unresolved(Hint::Created)
                        || those.quant == Quant::Unresolved(Hint::Antecedent)
                            && self.here_copy.is_some())
                    && those.filter.kind == Some(Noun::Token)
                    && those.filter.alts.is_empty()
                    && those.filter.posts.is_empty()
                    && those.filter.or.is_none() =>
                {
                    if let Some(token) = self.here.clone() {
                        *e = Effect::Create {
                            who: Player::You,
                            n: n.clone(),
                            token,
                        };
                        self.changed = true;
                    } else if let Some(Effect::CreateCopy {
                        tapped,
                        attacking,
                        mut of,
                        except,
                        ..
                    }) = self.here_copy.clone()
                    {
                        // The same object copied, the target said before
                        // and not a second one.
                        if matches!(
                            of.quant,
                            Quant::Target { .. }
                                | Quant::OtherTarget { .. }
                                | Quant::AnyTarget { .. }
                        ) {
                            of = Objects {
                                quant: Quant::Unresolved(Hint::Antecedent),
                                filter: ast::Filter::default(),
                            };
                        }
                        *e = Effect::CreateCopy {
                            n: n.clone(),
                            tapped,
                            attacking,
                            of,
                            except,
                        };
                        self.changed = true;
                    }
                }
                Effect::CreateThose {
                    by: Actor::Player(Player::You),
                    n,
                    those,
                } if those.quant == Quant::Unresolved(Hint::Antecedent)
                    && those.filter.kind == Some(Noun::Token)
                    && those.filter.alts.is_empty()
                    && those.filter.posts.is_empty()
                    && those.filter.or.is_none() =>
                {
                    if let Some(token) = self.last.clone() {
                        *e = Effect::Create {
                            who: Player::You,
                            n: n.clone(),
                            token,
                        };
                        self.changed = true;
                    }
                }
                _ => {}
            }
        }
        fn effect_done(&mut self, e: &mut Effect) {
            if matches!(e, Effect::Instead { .. }) {
                self.instead -= 1;
            }
        }
    }
    let mut v = Those {
        last: None,
        here: None,
        here_copy: None,
        instead: 0,
        changed: false,
    };
    for l in lines.iter_mut() {
        let Ok(a) = &mut l.parsed else { continue };
        let before = a.clone();
        v.changed = false;
        v.here = None;
        v.here_copy = None;
        a.walk(&mut v);
        if v.changed {
            l.said = Some(before);
        }
    }
}

/// "Target creature gets +2/+0 … Up to one other target creature gets
/// +0/+2 …" (Rally Maneuver): "other" excludes the targets the ability chose
/// before it that could be one of these, so one creature can't fill both
/// (CR 115.3; the card's ruling). With no such target before it, as in a
/// permanent's own enters trigger (Alharu) or after a target of another
/// type (Kinetic Ooze's creatures after an artifact or enchantment), it
/// excludes the object the ability is of ([other-target]). A quoted
/// ability is a scope of its own.
fn other_targets(lines: &mut [Line]) {
    use ast::{Adj, Filter, Objects, OtherThan, Quant};
    use std::collections::BTreeSet;
    use walk::{Visitor, Walk};
    // The card types an object of the filter could have; `None` for any.
    fn types(f: &Filter) -> Option<BTreeSet<&'static str>> {
        const ARTIFACT: &[&str] = &[
            "equipment",
            "vehicle",
            "fortification",
            "food",
            "treasure",
            "clue",
            "blood",
            "gold",
            "powerstone",
            "map",
            "incubator",
            "junk",
            "attraction",
            "contraption",
        ];
        const ENCHANTMENT: &[&str] = &[
            "aura",
            "saga",
            "class",
            "case",
            "room",
            "shrine",
            "cartouche",
            "curse",
            "rune",
            "role",
            "background",
        ];
        const CARD_TYPES: &[&str] = &[
            "artifact",
            "battle",
            "creature",
            "enchantment",
            "instant",
            "kindred",
            "land",
            "planeswalker",
            "sorcery",
        ];
        if f.alts.is_empty() {
            return None;
        }
        let mut all = BTreeSet::new();
        for alt in &f.alts {
            let mut here = BTreeSet::new();
            for a in alt {
                match a {
                    Adj::Type(t) => here.extend(CARD_TYPES.iter().find(|c| **c == t.as_str())),
                    Adj::Subtype(s) => {
                        let s = s.as_str();
                        if vocab::vocab().creature_types.contains(s) {
                            here.insert("creature");
                        } else if vocab::vocab().land_types.contains(s) {
                            here.insert("land");
                        } else if ARTIFACT.contains(&s) {
                            here.insert("artifact");
                        } else if ENCHANTMENT.contains(&s) {
                            here.insert("enchantment");
                        }
                    }
                    _ => {}
                }
            }
            if here.is_empty() {
                return None;
            }
            all.extend(here);
        }
        Some(all)
    }
    fn overlap(a: &Option<BTreeSet<&str>>, b: &Option<BTreeSet<&str>>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => !a.is_disjoint(b),
            _ => true,
        }
    }
    fn is_target(q: &Quant) -> bool {
        matches!(
            q,
            Quant::Target { .. }
                | Quant::OtherTarget { .. }
                | Quant::AnyNumberOfTarget
                | Quant::AnyNumberOfOtherTarget
                | Quant::AnyTarget { .. }
                | Quant::AnyOtherTarget { .. }
        )
    }
    // The targets said before, per open ability; and the modes of each open
    // `Modal`, read apart and held until its walk is done.
    #[allow(clippy::type_complexity)]
    struct Earlier(
        Vec<Vec<Option<BTreeSet<&'static str>>>>,
        Vec<Vec<Vec<ast::Effect>>>,
    );
    impl Visitor for Earlier {
        fn ability(&mut self, _: &mut ast::Ability) -> bool {
            self.0.push(Vec::new());
            true
        }
        fn ability_done(&mut self, _: &mut ast::Ability) {
            self.0.pop();
        }
        // Pain for All's "enchanted creature deals damage equal to its power
        // to any other target": with no earlier target, "other" is other
        // than the creature dealing the damage ([other-than-source]), not
        // the Aura. A source that is a target leaves it to `EarlierTargets`.
        fn effect(&mut self, e: &mut ast::Effect) {
            // Special Move's "Choose two — … • Dash Attack — Put two +1/+1
            // counters on target attacking or blocking creature you control.
            // • Foot Toss — Target creature you control deals damage equal
            // to its power to any other target": each mode is its own
            // instruction, so "other" excludes the targets said before in
            // its own mode only, never another mode's ([any-other-target],
            // [other-target]). The modes are taken out and read apart here,
            // so the walk going on finds them empty; `effect_done` puts
            // them back.
            if let ast::Effect::Modal { modes, .. } = e {
                let mut held = std::mem::take(modes);
                let before = self.0.last().cloned();
                for m in held.iter_mut() {
                    let mut apart = Earlier(before.iter().cloned().collect(), Vec::new());
                    for x in m.iter_mut() {
                        x.walk(&mut apart);
                    }
                }
                self.1.push(held);
                return;
            }
            let ast::Effect::Damage {
                source: Some(s),
                to,
                ..
            } = e
            else {
                return;
            };
            if is_target(&s.quant)
                // "{T}: ~ deals damage equal to his power to any other
                // target" granted (Iron Fist): the granter is the source,
                // as the card is.
                || matches!(s.quant, Quant::SelfRef | Quant::Granter | Quant::Unresolved(_))
                || self.0.last().is_some_and(|b| !b.is_empty())
            {
                return;
            }
            for r in to.iter_mut() {
                let ast::Recipient::Objects(o) = r else {
                    continue;
                };
                if o.quant
                    == (Quant::AnyOtherTarget {
                        n: ast::Amount::N(1),
                        up_to: false,
                        than: OtherThan::Source,
                    })
                {
                    o.quant = Quant::AnyTarget {
                        n: ast::Amount::N(1),
                        up_to: false,
                    };
                    o.filter.alts = vec![vec![Adj::OtherThan(Box::new(Objects {
                        quant: Quant::Unresolved(ast::Hint::Antecedent),
                        filter: Filter::default(),
                    }))]];
                }
            }
        }
        fn effect_done(&mut self, e: &mut ast::Effect) {
            if let ast::Effect::Modal { modes, .. } = e {
                *modes = self.1.pop().expect("held at the Modal's effect()");
            }
        }
        fn enter(&mut self, o: &mut Objects) -> bool {
            let Some(before) = self.0.last_mut() else {
                return true;
            };
            let mine = match o.quant {
                Quant::AnyTarget { .. } | Quant::AnyOtherTarget { .. } => {
                    Some(BTreeSet::from(["battle", "creature", "planeswalker"]))
                }
                _ => types(&o.filter),
            };
            match &mut o.quant {
                Quant::OtherTarget { than, .. } => {
                    if before.iter().any(|t| overlap(t, &mine)) {
                        *than = OtherThan::EarlierTargets;
                    }
                    before.push(mine);
                }
                Quant::AnyOtherTarget { than, .. } => {
                    if before.iter().any(|t| overlap(t, &mine)) {
                        *than = OtherThan::EarlierTargets;
                    }
                    before.push(mine);
                }
                Quant::Target { .. }
                | Quant::AnyNumberOfTarget
                | Quant::AnyNumberOfOtherTarget
                | Quant::AnyTarget { .. } => before.push(mine),
                _ => {}
            }
            true
        }
    }
    for l in lines.iter_mut() {
        let Ok(a) = &mut l.parsed else { continue };
        a.walk(&mut Earlier(Vec::new(), Vec::new()));
    }
}

impl Line {
    /// Whether the line's tree renders back into the line's own words; `None`
    /// for a line that did not parse.
    pub fn round_trip(&self) -> Option<Result<(), unparse::Diff>> {
        let a = self.parsed.as_ref().ok()?;
        let said = unparse::paragraph(self.said.as_ref().unwrap_or(a), self.continues);
        let toks = unparse::line_tokens(&self.text);
        // Named rewrite [gendered-pronoun]: "him", "his", "he's" are the
        // card's name, as the reader takes them on a line that breaks.
        Some(
            unparse::compare(&said, &toks)
                .or_else(|d| {
                    let named = lex::gendered(toks.clone());
                    match named != toks {
                        true => unparse::compare(&said, &named).map_err(|_| d),
                        false => Err(d),
                    }
                })
                // Named rewrite [plural-self-name]: a card named in the
                // plural ("When ~ enter, if they're not a token") is "they"
                // to its own text, and its verb agrees with "they".
                .or_else(|d| {
                    let named = plural_self(&toks);
                    match named != toks {
                        true => unparse::compare(&said, &named).map_err(|_| d),
                        false => Err(d),
                    }
                }),
        )
    }
}

/// [plural-self-name]: on a line that names the card (`~`), "they're not",
/// "they're" and "they were" said as the card's name with its verb in the
/// singular, as the renderer says `SelfRef`. Only a line with `~` in it, so
/// "they" of other objects on other lines never reads as the card.
fn plural_self(toks: &[lex::Tok]) -> Vec<lex::Tok> {
    use lex::Tok;
    if !toks.contains(&Tok::SelfRef) {
        return toks.to_vec();
    }
    let word = |w: &str| Tok::Word(w.into());
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let next = toks.get(i + 1);
        match &toks[i] {
            Tok::Word(w) if w == "they're" && next == Some(&word("not")) => {
                out.extend([Tok::SelfRef, word("isn't")]);
                i += 2;
            }
            Tok::Word(w) if w == "they're" => {
                out.extend([Tok::SelfRef, word("is")]);
                i += 1;
            }
            Tok::Word(w) if w == "they" && next == Some(&word("were")) => {
                out.extend([Tok::SelfRef, word("was")]);
                i += 2;
            }
            t => {
                out.push(t.clone());
                i += 1;
            }
        }
    }
    out
}

pub fn show(t: &lex::Tok) -> String {
    use lex::Tok::*;
    match t {
        Word(w) => w.clone(),
        Num(n) => n.to_string(),
        Sym(s) => format!("{{{s}}}"),
        Signed(s) => format!("{s:?}"),
        Pt(_) => "<pt>".into(),
        SelfRef => "~".into(),
        Comma => ",".into(),
        Period => ".".into(),
        Colon => ":".into(),
        Semi => ";".into(),
        Dash => "—".into(),
        Bullet => "•".into(),
        Quote => "\"".into(),
        Possessive => "'s".into(),
        Other(c) => c.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ast::*;

    #[test]
    fn paying_is_a_step_of_the_option_it_is_joined_to() {
        let effects = |a: &Ability| match a {
            Ability::Triggered { effect, .. } => effect.clone(),
            a => panic!("a trigger: {a:?}"),
        };
        let may_pays = |es: &[Effect]| {
            es.iter().any(|e| {
                matches!(e, Effect::May { then, .. }
                    if then.iter().any(|e| matches!(e, Effect::Pay { .. })))
            })
        };
        let selection = read(
            "Preferred Selection",
            "Enchantment",
            "At the beginning of your upkeep, look at the top two cards of your library. You may sacrifice this enchantment and pay {2}{G}{G}. If you do, put one of those cards into your hand. If you don't, put one of those cards on the bottom of your library.",
        );
        assert!(may_pays(&effects(&selection[0])), "{selection:?}");
        // Near miss: "pay" in a sentence of its own is no step of the option.
        let apart = read(
            "Some Card",
            "Enchantment",
            "At the beginning of your upkeep, you may sacrifice this enchantment. Pay {2}{G}{G}.",
        );
        assert!(!may_pays(&effects(&apart[0])), "{apart:?}");
    }

    #[test]
    fn a_creature_or_card_type_of_your_choice_describes_objects() {
        let of_choice = |a: &Ability| format!("{a:?}").contains("OfTypeOfChoice");
        let extinction = read(
            "Extinction",
            "Sorcery",
            "Destroy all creatures of the creature type of your choice.",
        );
        assert!(of_choice(&extinction[0]), "{extinction:?}");
        let pippin = read(
            "Pippin, Guard of the Citadel",
            "Legendary Creature",
            "{T}: Another target creature you control gains protection from the card type of your choice until end of turn.",
        );
        assert!(of_choice(&pippin[0]), "{pippin:?}");
        // Near miss: any land type is no set the post reads ([type-of-choice]).
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Destroy all creatures of the land type of your choice.",
        };
        assert!(read_face_unresolved(&face, "Some Card")[0].parsed.is_err());
    }

    #[test]
    fn an_x_that_counts_the_targets_is_the_whole_abilitys() {
        let first = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature",
                text,
            };
            read_face(&face, "Some Card").remove(0).parsed.ok()
        };
        let giga = first("When this creature enters, it deals X damage divided as you choose among up to X target creatures, where X is its power.");
        assert!(matches!(giga, Some(Ability::Where { .. })), "{giga:?}");
        // Near miss: X is how much damage, not which or how many targets.
        let bolt = first("When this creature enters, it deals X damage to target creature, where X is the amount of life you gained this turn.");
        assert!(
            matches!(&bolt, Some(a) if !matches!(a, Ability::Where { .. })),
            "{bolt:?}"
        );
        // Near miss: X in the target's filter is checked again on
        // resolution (Julian Bashir's ruling), so it stays the effect's.
        let bashir = first("Whenever this creature attacks, return target creature card with mana value X or less from your graveyard to the battlefield, where X is this creature's power.");
        assert!(
            matches!(&bashir, Some(a) if !matches!(a, Ability::Where { .. })),
            "{bashir:?}"
        );
    }

    fn read(name: &str, type_line: &str, text: &str) -> Vec<Ability> {
        read_face_unresolved(
            &Face {
                name,
                type_line,
                text,
            },
            name,
        )
        .into_iter()
        .map(|l| match l.parsed {
            Ok(a) => a,
            Err(b) => panic!("{}: broke at {:?} after {:?}", l.text, b.at, b.read),
        })
        .collect()
    }

    /// [cast-this-turn-permanent]: a creature "you cast this turn" was
    /// cast already; near miss, a creature spell you cast this turn is
    /// still to come ([next-spell-this-turn]).
    #[test]
    fn a_creature_you_cast_this_turn_was_cast_and_a_spell_is_yet_to_be() {
        let cycle = format!(
            "{:?}",
            read(
                "Cycle of Life",
                "Enchantment",
                "Return this enchantment to its owner's hand: Target creature you cast this turn has base power and toughness 0/1 until your next upkeep.",
            )
        );
        assert!(
            cycle.contains("CastThisTurn(You)") && !cycle.contains("WillCastThisTurn"),
            "{cycle}"
        );
        let insist = format!(
            "{:?}",
            read(
                "Insist",
                "Instant",
                "The next creature spell you cast this turn can't be countered.",
            )
        );
        assert!(insist.contains("WillCastThisTurn(You)"), "{insist}");
    }

    /// [devour-quality]: "Devour land 3" sacrifices lands; near miss,
    /// plain "Devour 2" is creatures, and a quality with no number is no
    /// devour at all.
    #[test]
    fn devour_with_a_quality_holds_what_it_sacrifices() {
        let keyword = |text: &str| {
            let read = read_face_unresolved(
                &Face {
                    name: "Test Devourer",
                    type_line: "Creature — Beast",
                    text,
                },
                "Test Devourer",
            );
            read.into_iter().next().unwrap().parsed.ok()
        };
        let land = format!("{:?}", keyword("Devour land 3"));
        assert!(
            land.contains("QualityN") && land.contains("Type(\"land\")") && land.contains("N(3)"),
            "{land}"
        );
        let plain = format!("{:?}", keyword("Devour 2"));
        assert!(plain.contains("param: Some(N(N(2)))"), "{plain}");
        assert_eq!(keyword("Devour land"), None);
    }

    /// [still-a-land]: "They're still lands." keeps the lands' type after
    /// several lands become creatures; near misses, a singular noun after
    /// "They're still", and a subject that refers back, are refused.
    #[test]
    fn several_lands_that_become_creatures_are_still_lands() {
        let line = |text: &str| {
            let read = read_face_unresolved(
                &Face {
                    name: "Test Awakening",
                    type_line: "Sorcery",
                    text,
                },
                "Test Awakening",
            );
            read.into_iter()
                .next()
                .unwrap()
                .parsed
                .ok()
                .map(|a| format!("{a:?}"))
        };
        let all = line(
            "All lands you control become 1/1 creatures until end of turn. They're still lands.",
        );
        assert!(
            all.as_ref()
                .is_some_and(|a| a.contains("keeps: Listed([Type(\"land\")])")),
            "{all:?}"
        );
        assert_eq!(
            line(
                "All lands you control become 1/1 creatures until end of turn. They're still land."
            ),
            None
        );
        assert_eq!(line("Untap up to six target lands. They become 6/6 Elemental creatures. They're still lands."), None);
    }

    /// [hexproof-from-quality]: "hexproof from instants" is a quality of
    /// objects; near miss, "hexproof from blue" stays a color.
    #[test]
    fn hexproof_from_a_quality_reads_as_protection_from_one_does() {
        let line = |text: &str| {
            let read = read_face_unresolved(
                &Face {
                    name: "Test Saint",
                    type_line: "Creature — Avatar",
                    text,
                },
                "Test Saint",
            );
            format!("{:?}", read.into_iter().next().unwrap().parsed.ok())
        };
        let instants = line("Lifelink, hexproof from instants");
        assert!(
            instants.contains("name: \"hexproof\", param: Some(Objects(")
                && instants.contains("Type(\"instant\")"),
            "{instants}"
        );
        let blue = line("Hexproof from blue");
        assert!(blue.contains("Colors([Blue])"), "{blue}");
    }

    /// [devoured]: "each creature it devoured" is what this card
    /// sacrificed to its devour; near miss, "devoured this way" is not.
    #[test]
    fn a_creature_it_devoured_is_one_this_card_sacrificed_to_devour() {
        let line = |text: &str| {
            let read = read_face_unresolved(
                &Face {
                    name: "Skullmulcher",
                    type_line: "Creature — Elemental",
                    text,
                },
                "Skullmulcher",
            );
            format!("{:?}", read.into_iter().next().unwrap().parsed.ok())
        };
        let it = line("When this creature enters, draw a card for each creature it devoured.");
        assert!(it.contains("Devoured(Objects { quant: SelfRef"), "{it}");
        let this_way =
            line("When this creature enters, draw a card for each creature devoured this way.");
        assert!(!this_way.contains("Devoured"), "{this_way}");
    }

    /// [station-striation]: a line below a station symbol is in its
    /// striation, the nearest symbol above it; a line above the first
    /// symbol is the card's at all times.
    #[test]
    fn a_line_below_a_station_symbol_is_part_of_its_static_ability() {
        let a = read(
            "Uthros Research Craft",
            "Artifact — Spacecraft",
            "Station (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 12+.)\nWhenever you cast an artifact spell, draw a card.\n3+ | Flying\n12+ | Trample\nThis Spacecraft gets +1/+0 for each artifact you control.",
        );
        let thresholds: Vec<Option<u32>> = a
            .iter()
            .map(|a| match a {
                Ability::Station { at_least, .. } => Some(*at_least),
                _ => None,
            })
            .collect();
        assert_eq!(thresholds, vec![None, None, Some(3), Some(12), Some(12)]);
        let Ability::Station { ability, .. } = &a[4] else {
            unreachable!()
        };
        assert!(matches!(**ability, Ability::Static(_)), "{ability:?}");
    }

    /// Near miss for [station-striation]: a die's results rows say "N+ |"
    /// too, and the line after one is no row's, in a sorcery or on a
    /// permanent that rolls.
    #[test]
    fn a_line_below_a_die_row_is_no_station_striation() {
        let a = read(
            "Test Roller",
            "Artifact",
            "{T}: Roll a d20.\n1—9 | Draw a card.\n10+ | Draw two cards.\nWhenever you draw a card, you gain 1 life.",
        );
        assert!(matches!(a[3], Ability::Triggered { .. }), "{:?}", a[3]);
        let a = read(
            "Test Divination",
            "Sorcery",
            "Roll a d20.\n1—14 | Draw a card.\n15+ | Draw two cards.\nYou gain 2 life.",
        );
        assert!(
            a.iter().all(|a| !matches!(a, Ability::Station { .. })),
            "{a:?}"
        );
    }

    #[test]
    fn its_namesake_reads_as_draw_three_then_proliferate() {
        let a = read(
            "Vivisurgeon's Insight",
            "Sorcery",
            "Draw three cards. Proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)",
        );
        assert_eq!(
            a,
            vec![Ability::Spell(vec![
                Effect::Draw {
                    who: Player::You,
                    n: Amount::N(3)
                },
                Effect::Action {
                    by: None,
                    name: "proliferate".into(),
                    n: None
                },
            ])]
        );
    }

    #[test]
    fn a_mana_dork_is_a_keyword_free_tap_ability() {
        let a = read("Llanowar Elves", "Creature — Elf Druid", "{T}: Add {G}.");
        assert!(matches!(
            &a[0],
            Ability::Activated { cost, effect, .. }
                if cost == &vec![Cost::Tap]
                && effect == &vec![Effect::AddMana(ManaAdd::Symbols(Mana(vec!["G".into()])))]
        ));
    }

    #[test]
    fn a_copy_s_choice_of_new_targets_belongs_to_each_copy() {
        // CR 707.10c: the choice is made as each copy is put on the stack,
        // so it sits on the Copy inside the loop, with no "may" after it.
        let a = read(
            "Thunderclap Drake",
            "Creature — Drake",
            "{2}{U}, Sacrifice this creature: When you next cast an instant or sorcery spell this turn, copy it for each time you've cast your commander from the command zone this game. You may choose new targets for the copies.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        let [Effect::DelayedNext { then, .. }] = effect.as_slice() else {
            panic!("{effect:?}")
        };
        let [Effect::Repeat { then, .. }] = then.as_slice() else {
            panic!("{then:?}")
        };
        assert!(
            matches!(
                then.as_slice(),
                [Effect::Copy {
                    may_choose_new_targets: true,
                    ..
                }]
            ),
            "{then:?}"
        );
    }

    #[test]
    fn a_new_templated_enters_trigger_reads_this_creature_as_itself() {
        let a = read(
            "Some Bear",
            "Creature — Bear",
            "When this creature enters, you gain 3 life.",
        );
        assert!(matches!(
            &a[0],
            Ability::Triggered { trigger: Trigger::When(e), .. }
                if matches!(&**e, Event::Enters { what, .. } if what.quant == Quant::SelfRef)
        ));
    }

    #[test]
    fn command_towers_mana_is_any_color_constrained_by_the_commander() {
        let a = read(
            "Command Tower",
            "Land",
            "{T}: Add one mana of any color in your commander's color identity.",
        );
        assert!(matches!(
            &a[0],
            Ability::Activated { effect, .. } if effect == &vec![Effect::AddMana(ManaAdd::Of {
                n: Amount::N(1),
                pick: Pick::AnyColor,
                within: Some(Palette::CommanderIdentity),
            })]
        ));
    }

    #[test]
    fn when_you_do_is_a_reflexive_trigger_not_a_condition() {
        let a = read(
            "Some Witch",
            "Creature — Human Warlock",
            "Whenever this creature attacks, you may sacrifice a creature. When you do, draw a card.",
        );
        let Ability::Triggered { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(&effect[1], Effect::WhenYouDo(_)), "{effect:?}");
    }

    #[test]
    fn an_if_after_the_trigger_is_an_intervening_if() {
        let a = read(
            "Some Ring",
            "Artifact",
            "When this artifact enters, if you cast it, draw a card.",
        );
        assert!(matches!(
            &a[0],
            Ability::Triggered { trigger: Trigger::InterveningIf(_, c), .. }
                if matches!(**c, Condition::YouCastIt(_))
        ));
    }

    #[test]
    fn a_trailing_where_binds_x_in_every_clause_of_its_sentence() {
        let a = read(
            "Some Merchant",
            "Creature — Zombie",
            "When this creature enters, each opponent loses X life and you gain X life, where X is your devotion to black.",
        );
        let Ability::Triggered { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        let [Effect::Where { then, x }] = &effect[..] else {
            panic!("{effect:?}")
        };
        assert_eq!(then.len(), 2);
        assert_eq!(
            x,
            &Amount::Devotion {
                who: Player::You,
                to: Palette::Listed(vec![Color::Black])
            }
        );
    }

    #[test]
    fn the_verb_after_may_keeps_the_subject_before_it() {
        let a = read(
            "Some Denial",
            "Instant",
            "Counter target spell. Its controller may draw up to two cards.",
        );
        let Ability::Spell(effect) = &a[0] else {
            panic!("{a:?}")
        };
        let Effect::May { who, then } = &effect[1] else {
            panic!("{effect:?}")
        };
        assert!(matches!(who, Player::ControllerOf(_)));
        assert!(matches!(
            &then[0],
            Effect::Draw {
                who: Player::ControllerOf(_),
                n: Amount::UpTo(_)
            }
        ));
    }

    #[test]
    fn a_counter_replacement_reads_its_event_and_its_bigger_count() {
        let a = read(
            "Some Scales",
            "Enchantment",
            "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        let Static::Replacement { event, instead } = &s[0] else {
            panic!("{s:?}")
        };
        assert!(matches!(**event, Event::CountersPut { by: None, .. }));
        // Said in the passive: put by whoever was putting them, not by "you".
        assert!(matches!(
            &instead[0],
            Effect::CountersArePut { n: Amount::Plus(n, 1), .. } if **n == Amount::ThatMany
        ));
    }

    #[test]
    fn a_tax_on_attacking_you_names_its_payer_and_its_count() {
        let a = read(
            "Some Prison",
            "Enchantment",
            "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(
            &s[0],
            Static::Restrict {
                rule: Restriction::UnlessPays { rule, per: Some(_), .. },
                ..
            } if **rule == Restriction::CantAttackPlayer(Player::You)
        ));
    }

    #[test]
    fn mana_for_each_color_binds_that_color_per_color() {
        let a = read(
            "Some Tender",
            "Creature — Elf",
            "{T}: For each color among permanents you control, add one mana of that color.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        let [Effect::ForEachColor {
            among: Palette::ColorsOf(_),
            then,
        }] = &effect[..]
        else {
            panic!("{effect:?}")
        };
        assert_eq!(
            then,
            &vec![Effect::AddMana(ManaAdd::Of {
                n: Amount::N(1),
                pick: Pick::Stated,
                within: Some(Palette::That),
            })]
        );
    }

    #[test]
    fn a_clone_keeps_what_its_except_adds() {
        let a = read(
            "Some Metamorph",
            "Artifact Creature — Phyrexian Shapeshifter",
            "You may have this creature enter as a copy of any artifact or creature on the battlefield, except it's an artifact in addition to its other types.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(
            &s[0],
            Static::EntersAsCopy { may: true, except, .. }
                if except == &vec![Exception::AlsoIs(vec![Adj::Type("artifact".into())])]
        ));
    }

    #[test]
    fn exiling_a_countered_spell_replaces_where_it_would_go() {
        let a = read(
            "Some Negation",
            "Instant",
            "Counter target spell. If that spell is countered this way, exile it instead of putting it into its owner's graveyard.",
        );
        let Ability::Spell(effect) = &a[0] else {
            panic!("{a:?}")
        };
        let Effect::If { cond, then, .. } = &effect[1] else {
            panic!("{effect:?}")
        };
        assert!(matches!(cond, Condition::ThisWay(e) if matches!(**e, Event::Countered(_))));
        assert!(matches!(
            &then[0],
            Effect::InsteadOf { then, of }
                if matches!(**then, Effect::Exile(_))
                && matches!(**of, Effect::Move { to: Zone::OwnersGraveyard, .. })
        ));
    }

    #[test]
    fn on_top_and_on_the_bottom_say_which_end_of_the_library() {
        let a = read(
            "Some Oracle",
            "Sorcery",
            "Look at the top three cards of your library. Put up to one of them on top of your library and the rest on the bottom of your library in a random order.",
        );
        let Ability::Spell(effect) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(
            &effect[1],
            Effect::Move { what, to: Zone::TopOfLibrary(Player::You), .. }
                if what.quant == Quant::UpTo(Amount::N(1))
        ));
        assert!(matches!(
            &effect[2],
            Effect::Move {
                to: Zone::BottomOfLibrary(Player::You),
                order: Some(Order::Random),
                ..
            }
        ));
    }

    #[test]
    fn a_land_that_becomes_a_creature_says_it_is_still_a_land() {
        let a = read(
            "Some Touch",
            "Sorcery",
            "Target land becomes a 2/2 creature that's still a land.",
        );
        assert!(matches!(
            &a[0],
            Ability::Spell(e) if matches!(&e[0], Effect::Becomes { keeps: Keeps::Listed(k), .. }
                if k == &vec![Adj::Type("land".into())])
        ));
    }

    #[test]
    fn token_is_a_kind_of_object_even_last_in_a_list_of_types() {
        let a = read(
            "Some Kitty",
            "Creature — Cat",
            "{2}, Sacrifice another creature or token: Draw a card.",
        );
        let Ability::Activated { cost, .. } = &a[0] else {
            panic!("{a:?}")
        };
        let Cost::Sacrifice(o) = &cost[1] else {
            panic!("{cost:?}")
        };
        assert_eq!(o.filter.alts, vec![vec![Adj::Type("creature".into())]]);
        assert_eq!(
            o.filter.or.as_ref().and_then(|f| f.kind.clone()),
            Some(Noun::Token)
        );
    }

    #[test]
    fn a_leading_for_each_repeats_its_clauses_per_object() {
        let a = read(
            "Some Cathar",
            "Creature — Human Knight",
            "Whenever you attack, for each opponent, create a 1/1 white Human creature token that's tapped and attacking that player or a planeswalker they control.",
        );
        let Ability::Triggered { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        let [Effect::ForEach { then, .. }] = &effect[..] else {
            panic!("{effect:?}")
        };
        assert!(matches!(
            &then[0],
            Effect::Create { token, .. } if token.tapped && matches!(token.attacking, Some(Recipient::Or(_)))
        ));
    }

    #[test]
    fn one_subject_takes_a_list_of_predicates() {
        let a = read(
            "Some Regalia",
            "Artifact — Equipment",
            "Equipped creature has ward {2}, is an Assassin in addition to its other types, and can't be blocked.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(&s[0], Static::Modify { .. }));
        assert!(matches!(&s[1], Static::AlsoIs { .. }));
        assert!(matches!(
            &s[2],
            Static::Restrict {
                rule: Restriction::CantBeBlocked,
                ..
            }
        ));
    }

    #[test]
    fn a_cost_reduction_can_hang_on_a_condition() {
        let a = read(
            "Some Bend",
            "Instant",
            "This spell costs {3} less to cast if you control a creature with power 4 or greater.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(
            &s[0],
            Static::If { cond: Condition::YouControl(_), then, .. } if matches!(then[0], Static::CostChange { less: true, .. })
        ));
    }

    #[test]
    fn a_pawprint_spell_reads_its_worth_and_each_mode() {
        let a = read(
            "Season of Weaving",
            "Sorcery",
            "Choose up to five {P} worth of modes. You may choose the same mode more than once.\n{P} — Draw a card.\n{P}{P}{P} — Return each nonland, nontoken permanent to its owner's hand.",
        );
        assert_eq!(a[0], Ability::PawprintWorth(5));
        assert!(
            matches!(&a[1], Ability::PawprintMode { pawprints: 1, effect }
            if matches!(effect[0], Effect::Draw { .. }))
        );
        assert!(
            matches!(&a[2], Ability::PawprintMode { pawprints: 3, effect }
            if matches!(effect[0], Effect::Move { .. }))
        );
    }

    /// Near misses: the worth without "You may choose the same mode more
    /// than once", and a pawprint before a colon, are not read as these.
    #[test]
    fn a_pawprint_needs_the_repeat_sentence_and_a_dash() {
        let lines = |text| {
            read_face_unresolved(
                &Face {
                    name: "Some Season",
                    type_line: "Sorcery",
                    text,
                },
                "Some Season",
            )
        };
        let worth = lines("Choose up to five {P} worth of modes.");
        assert!(!matches!(worth[0].parsed, Ok(Ability::PawprintWorth(_))));
        let colon = lines("{P}: Draw a card.");
        assert!(!matches!(colon[0].parsed, Ok(Ability::PawprintMode { .. })));
    }

    #[test]
    fn two_card_types_joined_by_or_are_a_card_type_choice() {
        let a = read(
            "Some Way",
            "Sorcery",
            "Choose creature or land. Reveal the top four cards of your library. Put all cards of the chosen type revealed this way into your hand and the rest into your graveyard.",
        );
        let Ability::Spell(e) = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(
            e[0],
            Effect::Choose(Choice::CardTypeAmong(vec![
                "creature".into(),
                "land".into()
            ]))
        );
        // Near miss: the list doesn't end the clause, so these are objects.
        let a = read(
            "Some Weaving",
            "Sorcery",
            "Choose artifact or creature you control. Create a token that's a copy of it.",
        );
        let Ability::Spell(e) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(
            e.iter()
                .any(|e| matches!(e, Effect::Choose(Choice::Objects(_)))),
            "{e:?}"
        );
    }

    #[test]
    fn a_card_name_can_hold_a_possessive() {
        let a = read(
            "Some Firemaw",
            "Creature — Dragon",
            "When this creature enters, you may search your library and/or graveyard for a card named Chandra, Flame's Catalyst, reveal it, and put it into your hand. If you search your library this way, shuffle.",
        );
        let shown = format!("{a:?}");
        assert!(
            shown.contains(r#"NamedCard("Chandra, Flame's Catalyst")"#),
            "{shown}"
        );
        // Near miss: a possessive no word of the name follows is not read
        // into the name.
        let l = read_face_unresolved(
            &Face {
                name: "Some Bolt",
                type_line: "Instant",
                text: "Destroy target creature named Krosan's.",
            },
            "Some Bolt",
        );
        let parsed = l[0].parsed.as_ref().ok();
        assert!(!format!("{parsed:?}").contains("krosan's"), "{parsed:?}");
    }

    #[test]
    fn a_land_played_is_an_object_with_the_zone_it_was_played_from() {
        let a = read(
            "Some Nalaar",
            "Legendary Creature — Human Artificer",
            "Whenever you play a land from exile or cast a spell from exile, you gain 2 life.\nWhen you play another land, sacrifice this creature.",
        );
        let Ability::Triggered {
            trigger: Trigger::When(e),
            ..
        } = &a[0]
        else {
            panic!("{a:?}")
        };
        let Event::Or(v) = e.as_ref() else {
            panic!("{e:?}")
        };
        assert!(matches!(&v[0], Event::PlaysLand { who: Player::You, what }
            if what.filter.posts == vec![Post::CastFrom(Zone::Exile)]));
        assert!(
            matches!(&a[1], Ability::Triggered { trigger: Trigger::When(e), .. }
            if matches!(e.as_ref(), Event::PlaysLand { what, .. } if what.quant == Quant::Another))
        );
        // Near miss: "play" of an object that isn't a land is no land drop
        // (no kind, so only the land filter refuses it).
        let l = read_face_unresolved(
            &Face {
                name: "Some Nalaar",
                type_line: "Creature — Human",
                text: "Whenever an opponent plays an artifact, you gain 2 life.",
            },
            "Some Nalaar",
        );
        let parsed = l[0].parsed.as_ref().ok();
        assert!(!format!("{parsed:?}").contains("PlaysLand"), "{parsed:?}");
    }

    #[test]
    fn a_spree_mode_reads_its_added_cost() {
        let a = read(
            "Some Favor",
            "Instant",
            "+ {1} — Change the target of target spell or ability with a single target.",
        );
        assert!(matches!(
            &a[0],
            Ability::Spree { cost, effect } if cost == &Mana(vec!["1".into()])
                && matches!(effect[0], Effect::ChangeTarget(_))
        ));
    }

    #[test]
    fn a_bonus_with_no_duration_needs_one_said_before_it() {
        let a = read(
            "Some Stampede",
            "Sorcery",
            "Until end of turn, creatures you control gain trample and get +X/+X, where X is the greatest power among creatures you control.",
        );
        // The one bonus inside the "where" takes the duration ([lead-
        // permission-duration], b66).
        assert!(
            matches!(&a[0], Ability::Spell(e) if matches!(&e[0], Effect::Where { then, .. }
            if matches!(then[..], [Effect::Modify { dur: Duration::UntilEndOfTurn, .. }])))
        );
        // Without the leading duration, the first bonus would last forever.
        let lines = read_face(
            &Face {
                name: "Some Veteran",
                type_line: "Creature — Human Soldier",
                text: "Whenever this creature attacks, attacking red creatures get +2/+0 and attacking white creatures get +0/+2 until end of turn.",
            },
            "Some Veteran",
        );
        if let Ok(a) = &lines[0].parsed {
            assert!(!format!("{a:?}").contains("dur: Permanent"), "{a:?}");
        }
    }

    #[test]
    fn an_aura_that_makes_a_new_creature_says_what_it_is_has_and_loses() {
        let a = read(
            "Some Mutation",
            "Enchantment — Aura",
            "Enchanted creature is an Insect artifact creature with base power and toughness 0/1 and has indestructible, and it loses all other abilities, card types, and creature types.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(&s[0], Static::Is { types: TypeSet::Listed(t), .. } if t.len() == 3));
        assert!(matches!(&s[1], Static::BasePt { .. }));
        assert!(matches!(&s[2], Static::Modify { has, .. } if has.len() == 1));
        assert_eq!(
            s[3],
            Static::Loses {
                what: match &s[0] {
                    Static::Is { what, .. } => what.clone(),
                    _ => unreachable!(),
                },
                lost: [
                    Characteristic::Abilities,
                    Characteristic::CardTypes,
                    Characteristic::CreatureTypes
                ]
                .map(|of| Lost::All { other: true, of })
                .to_vec(),
            }
        );
    }

    #[test]
    fn a_damage_doubler_replaces_the_amount_and_keeps_the_recipient() {
        let a = read(
            "Some Tyrant",
            "Creature — Dragon",
            "If a source you control would deal damage to an opponent or a permanent an opponent controls, it deals double that damage instead.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        let Static::Replacement { event, instead } = &s[0] else {
            panic!("{s:?}")
        };
        assert!(matches!(**event, Event::DealsDamageTo { .. }));
        assert!(matches!(
            &instead[0],
            Effect::ThatDamage { n: Amount::Twice(n), to: None, .. } if **n == Amount::ThatDamage
        ));
    }

    #[test]
    fn digging_until_a_card_names_the_verb_and_the_card_it_stops_at() {
        let a = read(
            "Some Conqueror",
            "Creature — Elder Giant",
            "When this creature enters, each player exiles cards from the top of their library until they exile a nonland card.",
        );
        let Ability::Triggered { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(
            &effect[0],
            Effect::UntilFound { who: Player::Each, verb: DigVerb::Exile, zone: Zone::TopOfLibrary(Player::That), until }
                if until.filter.alts == vec![vec![Adj::Non("land".into())]]
        ));
    }

    #[test]
    fn a_repeated_process_is_every_sentence_after_it() {
        let a = read(
            "Some Torment",
            "Sorcery",
            "Repeat the following process X times. Each opponent loses 3 life unless that player sacrifices a nonland permanent of their choice or discards a card.",
        );
        let Ability::Spell(effect) = &a[0] else {
            panic!("{a:?}")
        };
        let [Effect::Repeat {
            times: Amount::X,
            then,
        }] = &effect[..]
        else {
            panic!("{effect:?}")
        };
        assert!(matches!(
            &then[0],
            Effect::Unless { who: Player::That, cost, .. } if matches!(&cost[..], [Cost::OneOf(c)] if c.len() == 2)
        ));
    }

    #[test]
    fn one_player_takes_a_list_of_trigger_verbs_that_ends_in_or() {
        let a = read(
            "Some Pairs",
            "Enchantment",
            "Whenever an opponent attacks you with two or more creatures, draws their second card each turn, or casts their second spell each turn, you draw a card.",
        );
        assert!(matches!(
            &a[0],
            Ability::Triggered { trigger: Trigger::When(e), .. }
                if matches!(&**e, Event::Or(v) if v.len() == 3
                    && matches!(&v[0], Event::AttacksWith { at: Some(Recipient::Player(Player::You)), .. }))
        ));
        // A comma with no "or" after it ends the trigger, not the list.
        let a = read(
            "Some Necropotence",
            "Enchantment",
            "Whenever you discard a card, exile that card from your graveyard.",
        );
        assert!(matches!(
            &a[0],
            Ability::Triggered { trigger: Trigger::When(e), .. } if matches!(**e, Event::Discards { .. })
        ));
    }

    #[test]
    fn a_zone_after_a_compared_amount_belongs_to_the_object_compared() {
        let a = read(
            "Some Vial",
            "Artifact",
            "{T}: You may put a creature card with mana value equal to the number of charge counters on this artifact from your hand onto the battlefield.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        let Effect::May { then, .. } = &effect[0] else {
            panic!("{effect:?}")
        };
        assert!(matches!(
            &then[0],
            Effect::Move { what, .. } if what.filter.posts.last() == Some(&Post::In(Zone::Hand(Player::You)))
        ));
    }

    #[test]
    fn a_damage_clause_after_and_keeps_the_subject_before_it() {
        let a = read(
            "Some Satyr",
            "Creature — Satyr",
            "{1}{R}: This creature gets +1/+0 until end of turn and deals 1 damage to you.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(
            &effect[1],
            Effect::Damage { source: Some(o), .. } if o.quant == Quant::SelfRef
        ));
    }

    #[test]
    fn an_extra_combat_says_which_phase_it_follows() {
        let a = read(
            "Some Assault",
            "Enchantment",
            "{3}{R}{R}: Untap all creatures you control. After this main phase, there is an additional combat phase followed by an additional main phase. Activate only as a sorcery.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(
            effect[1],
            Effect::AdditionalPhases {
                after: Some(PhaseKind::Main),
                phases: vec![PhaseKind::Combat, PhaseKind::Main],
            }
        );
    }

    #[test]
    fn each_other_keeps_its_other() {
        let a = read(
            "Some Mimic",
            "Artifact Creature — Shapeshifter",
            "Each other creature you control of the chosen type enters with an additional +1/+1 counter on it.",
        );
        assert!(matches!(
            &a[0],
            Ability::Static(s) if matches!(&s[0], Static::EntersWithCounters { what, n: Amount::Additional(_), .. }
                if what.quant == Quant::Each && what.filter.alts[0][0] == Adj::State(State::Other))
        ));
    }

    #[test]
    fn counters_a_returned_permanent_enters_with_wrap_the_move() {
        let a = read(
            "Some Persist",
            "Sorcery",
            "Return target nonlegendary creature card from your graveyard to the battlefield with a -1/-1 counter on it.",
        );
        // Given as it enters (CR 122.6), so no `PutCounters` after the move.
        assert!(matches!(
            &a[0],
            Ability::Spell(e) if matches!(&e[0], Effect::EntersWith { effect, n: Amount::N(1), .. }
                if matches!(**effect, Effect::Move { to: Zone::Battlefield, .. }))
        ));
    }

    #[test]
    fn after_may_an_objects_verb_is_said_with_have() {
        let a = read(
            "Some Pinnacle",
            "Land",
            "Whenever a Mountain you control enters, if you control at least five other Mountains, you may have this land deal 3 damage to any target.",
        );
        let Ability::Triggered {
            trigger: Trigger::InterveningIf(_, c),
            effect,
            ..
        } = &a[0]
        else {
            panic!("{a:?}")
        };
        assert!(
            matches!(&**c, Condition::YouControl(o) if o.quant == Quant::AtLeast(Amount::N(5)))
        );
        // The land deals the damage; "you" only chooses whether it does.
        assert!(matches!(
            &effect[0],
            Effect::May { who: Player::You, then } if matches!(&then[0], Effect::Damage { source: Some(s), .. } if s.quant == Quant::SelfRef)
        ));
    }

    #[test]
    fn its_graveyard_is_its_owners_and_its_controllers_is_another_zone() {
        let zone_of = |text: &str| {
            let a = read("Some Loch", "Instant", text);
            let Ability::Spell(e) = &a[0] else {
                panic!("{a:?}")
            };
            let Effect::Counter { what, .. } = &e[0] else {
                panic!("{e:?}")
            };
            let [Post::With(Compare {
                value: Amount::CountOf(cards),
                ..
            })] = &what.filter.posts[..]
            else {
                panic!("{what:?}")
            };
            cards.filter.posts.clone()
        };
        let it = Box::new(Objects {
            quant: Quant::Unresolved(Hint::Antecedent),
            filter: Filter::default(),
        });
        // CR 400.3: an object's graveyard is only ever its owner's.
        assert_eq!(
            zone_of("Counter target spell with mana value less than or equal to the number of cards in its graveyard."),
            vec![Post::In(Zone::Graveyard(Player::OwnerOf(it.clone())))]
        );
        // A spell or a stolen permanent may be controlled by a player who
        // does not own it, so its controller's graveyard is another zone.
        assert_eq!(
            zone_of("Counter target spell with mana value less than or equal to the number of cards in its controller's graveyard."),
            vec![Post::In(Zone::Graveyard(Player::ControllerOf(it)))]
        );
    }

    #[test]
    fn a_sentence_about_the_reflexive_targets_it_belongs_to_that_trigger() {
        let a = read(
            "Some Guide",
            "Creature — Human Cleric",
            "Whenever you attack, you may pay {E}{E}{E}. When you do, put two +1/+1 counters and a flying counter on target attacking creature. It becomes an Angel in addition to its other types.",
        );
        let Ability::Triggered { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        // "It" is the creature the reflexive trigger targets, so it becomes
        // an Angel when that trigger resolves, not when this one does.
        assert_eq!(effect.len(), 2, "{effect:?}");
        assert!(matches!(&effect[1], Effect::WhenYouDo(then)
            if matches!(&then[..], [Effect::PutCountersEach { counters, .. }, Effect::Becomes { .. }] if counters.len() == 2)));
    }

    #[test]
    fn an_instants_lines_that_are_not_its_effect_get_their_own_kind() {
        // CR 113.6g: it works on the stack, so it is a static, as on a
        // creature, not something the spell does as it resolves.
        let a = read("Some Decay", "Instant", "This spell can't be countered.");
        assert!(matches!(&a[0], Ability::Static(s)
            if matches!(&s[..], [Static::Restrict { rule: Restriction::CantBeCountered, .. }])));
        let a = read(
            "Some Firecraft",
            "Sorcery",
            "Spell mastery — If there are two or more instant and/or sorcery cards in your graveyard, this spell can't be countered.",
        );
        assert!(matches!(&a[0], Ability::Labelled { ability, .. }
            if matches!(&**ability, Ability::Static(s) if matches!(&s[..], [Static::If { .. }]))));
        // A Pact's upkeep trigger is created as it resolves (CR 603.7a),
        // and losing the game is part of it.
        let a = read(
            "Some Pact",
            "Instant",
            "Counter target spell.\nAt the beginning of your next upkeep, pay {3}{U}{U}. If you don't, you lose the game.",
        );
        assert!(matches!(&a[1], Ability::Spell(e)
            if matches!(&e[..], [Effect::Delayed { step: Step::Upkeep(Whose::YourNext), then }]
                if matches!(&then[..], [Effect::Pay { .. }, Effect::IfYouDont(_)]))));
        // A cost said in words after a keyword's dash is the keyword's.
        for (text, cost) in [
            (
                "Buyback—Pay 3 life, Discard a card at random.",
                "posts: [AtRandom]",
            ),
            ("Replicate—Pay {E}{E}{E}.", "Energy(3)"),
            ("Kicker—Forage.", "ActionAlone(\"forage\")"),
            (
                "Splice onto Arcane—An opponent gains 5 life.",
                "PlayerGainsLife",
            ),
        ] {
            let a = read("Some Bolt", "Sorcery", text);
            assert!(
                matches!(&a[0], Ability::Keywords(_)) && format!("{a:?}").contains(cost),
                "{text}: {a:?}"
            );
        }
    }

    #[test]
    fn the_sentences_after_a_delayed_trigger_are_its() {
        let a = read(
            "Some Encampment",
            "Land",
            "{2}{W}, {T}: Whenever you attack this turn, create two 1/1 red Warrior creature tokens that are tapped and attacking. Sacrifice them at the beginning of the next end step.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        // The tokens exist only once it has triggered, so each attack makes
        // its own and sacrifices its own.
        let [Effect::During { then, .. }] = &effect[..] else {
            panic!("{effect:?}")
        };
        assert!(matches!(&then[..], [Effect::DelayedWhenever { then, .. }]
            if matches!(&then[..], [Effect::Create { .. }, Effect::Delayed { .. }])));
        // A sentence naming a new target is the spell's, chosen as it is
        // cast; a second "When …" is a trigger of its own.
        let a = read(
            "Some Feeding",
            "Sorcery",
            "Choose target creature an opponent controls. When that creature dies this turn, you gain 3 life. Target creature you control fights that creature.",
        );
        let Ability::Spell(effect) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(
            matches!(
                &effect[..],
                [
                    Effect::Choose(_),
                    Effect::During { .. },
                    Effect::Fight { .. }
                ]
            ),
            "{effect:?}"
        );
        let a = read(
            "Some Mount",
            "Creature — Horse",
            "{T}: Target creature you control gets +1/+1 until end of turn. When this creature leaves the battlefield this turn, sacrifice that creature. When the creature leaves the battlefield this turn, sacrifice this creature.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(effect.len(), 3, "{effect:?}");
    }

    #[test]
    fn a_sentence_about_what_an_option_brought_in_is_the_options() {
        let a = read(
            "Some Breach",
            "Instant — Arcane",
            "You may put a creature card from your hand onto the battlefield. That creature gains haste. Sacrifice that creature at the beginning of the next end step.",
        );
        // No creature, no haste and no sacrifice: both are the option's.
        assert!(matches!(&a[0], Ability::Spell(e)
            if matches!(&e[..], [Effect::May { then, .. }]
                if matches!(&then[..], [Effect::Move { .. }, Effect::Modify { .. }, Effect::Delayed { .. }]))));
        let a = read(
            "Some Ray",
            "Sorcery",
            "Tap all creatures target player controls. You may pay any amount of {E}. If you do, choose up to that many creatures tapped this way. Put a stun counter on each of them.",
        );
        let Ability::Spell(e) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(
            matches!(&e[2], Effect::IfYouDo(then)
            if matches!(&then[..], [Effect::Choose(_), Effect::PutCounters { .. }])),
            "{e:?}"
        );
        // "The rest" were looked at either way, so they stay outside.
        let a = read(
            "Some Symbiosis",
            "Sorcery",
            "Look at the top seven cards of your library. You may put a creature card from among them onto the battlefield. If that card has mana value 3 or less, it enters with three additional +1/+1 counters on it. Put the rest on the bottom of your library in a random order.",
        );
        assert!(matches!(&a[0], Ability::Spell(e)
            if matches!(&e[..], [Effect::LookAtTop { .. }, Effect::May { then, .. }, Effect::Move { .. }] if then.len() == 2)));
    }

    #[test]
    fn those_players_after_a_loop_are_the_loops_controllers() {
        let a = read(
            "Some Creativity",
            "Sorcery",
            "Destroy X target artifacts and/or creatures. For each permanent destroyed this way, its controller reveals cards from the top of their library until an artifact or creature card is revealed and exiles that card. Those players put the exiled cards onto the battlefield, then shuffle.",
        );
        let Ability::Spell(e) = &a[0] else {
            panic!("{a:?}")
        };
        let Effect::ForEach { each, .. } = &e[1] else {
            panic!("{e:?}")
        };
        let those = Player::Those(Box::new(Player::ControllerOf(Box::new(each.clone()))));
        assert!(matches!(&e[2], Effect::Performed { by, .. } if *by == those));
        assert_eq!(e[3], Effect::Shuffle(those));
    }

    #[test]
    fn a_pronoun_for_the_card_is_the_card() {
        let me = || Objects {
            quant: Quant::SelfRef,
            filter: Filter::default(),
        };
        // A gendered pronoun names only a character card itself.
        let a = read(
            "Ajani, Nacatl Avenger",
            "Legendary Planeswalker — Ajani",
            "0: Create a 2/1 white Cat Warrior creature token. When you do, if you control a red permanent other than Ajani, he deals damage equal to the number of creatures you control to any target.",
        );
        assert!(
            format!("{a:?}").contains(&format!("Damage {{ source: Some({:?})", me())),
            "{a:?}"
        );
        // The sentence before names only the card, so "it" is the card.
        let a = read(
            "Tyvar, the Pummeler",
            "Legendary Creature — Elf Warrior",
            "Tap another untapped creature you control: Tyvar gains indestructible until end of turn. Tap it.",
        );
        assert!(
            matches!(&a[0], Ability::Activated { effect, .. } if effect[1] == Effect::Tap(me()))
        );
        // Damage to a bare "them" is a player's.
        let a = read(
            "Some Vortex",
            "Enchantment",
            "At the beginning of each player's upkeep, this enchantment deals 1 damage to them.",
        );
        assert!(matches!(&a[0], Ability::Triggered { effect, .. }
            if matches!(&effect[0], Effect::Damage { to, .. } if to == &vec![Recipient::Player(Player::That)])));
        // "The exiled card" no earlier verb exiled is the linked ability's
        // (CR 607.2a), and so is "exiled with it".
        let linked = Post::ExiledWith(Box::new(me()));
        for text in [
            "{2}, {T}: You may copy the exiled card. If you do, you may cast the copy without paying its mana cost.",
            "This creature enters with a +1/+1 counter on it for each instant and sorcery card exiled with it.",
        ] {
            let a = read("Some Scepter", "Artifact", text);
            assert!(format!("{a:?}").contains(&format!("{linked:?}")), "{text}: {a:?}");
        }
        // "from among the nonland permanents they control" is all of them.
        let a = read(
            "Some Gearhulk",
            "Artifact Creature — Construct",
            "When this creature enters, each player chooses an artifact, a creature, an enchantment, and a planeswalker from among the nonland permanents they control, then sacrifices the rest.",
        );
        assert!(
            format!("{a:?}").contains("among: Objects { quant: All"),
            "{a:?}"
        );
    }

    #[test]
    fn other_and_lesser_on_a_trigger_are_said_of_its_object() {
        let triggering = Objects {
            quant: Quant::Unresolved(Hint::Triggering),
            filter: Filter::default(),
        };
        let a = read(
            "Some Pinnacle",
            "Land",
            "Whenever a Mountain you control enters, if you control at least five other Mountains, you may have this land deal 3 damage to any target.",
        );
        let Ability::Triggered {
            trigger: Trigger::InterveningIf(_, c),
            ..
        } = &a[0]
        else {
            panic!("{a:?}")
        };
        // Other than the Mountain that entered: "five or more Mountains
        // other than that new one" (Valakut's ruling).
        assert!(matches!(&**c, Condition::YouControl(o)
            if o.filter.alts == vec![vec![Adj::OtherThan(Box::new(triggering.clone())), Adj::Subtype("mountain".into())]]));
        let a = read(
            "Some Hierophant",
            "Creature — Kor Cleric",
            "Whenever this creature or another Cleric you control dies, return target Cleric card with lesser mana value from your graveyard to the battlefield.",
        );
        assert!(
            format!("{a:?}").contains(&format!("ManaValueOf({triggering:?})")),
            "{a:?}"
        );
        // With no event object, "lesser" is than what the effect named.
        let a = read(
            "Some Goliath",
            "Creature — Dragon",
            "At the beginning of your end step, you may sacrifice another creature. If you do, reveal cards from the top of your library until you reveal a nonlegendary creature card with lesser mana value, put it onto the battlefield, then put the rest on the bottom of your library in a random order.",
        );
        assert!(!format!("{a:?}").contains("Triggering"), "{a:?}");
    }

    #[test]
    fn what_mana_does_to_the_spell_it_pays_for_happens_as_it_is_spent() {
        let a = read(
            "Some Arena",
            "Land",
            "{R}, {T}, Exert this land: Add {R}{R}. If any of that mana is spent on a creature spell, it gains haste until end of turn.",
        );
        // CR 106.6: as the mana is spent, not as the ability resolves, when
        // none of it has been spent yet.
        assert!(matches!(&a[0], Ability::Activated { effect, .. }
            if matches!(&effect[1], Effect::OnSpend { of: SpentOf::Any, then, .. } if matches!(then[0], Effect::Modify { .. }))));
        let a = read(
            "Some Palace",
            "Land",
            "{1}, {T}: Add one mana of any color in your commander's color identity. If you spend this mana to cast your commander, it enters with a number of additional +1/+1 counters on it equal to the number of times it's been cast from the command zone this game.",
        );
        assert!(matches!(&a[0], Ability::Activated { effect, .. }
            if matches!(&effect[1], Effect::OnSpend { of: SpentOf::All, .. })));
    }

    #[test]
    fn a_qualifier_after_a_list_said_with_one_article_holds_of_each_kind() {
        let posts = |text: &str| {
            let a = read("Some Stupor", "Instant", text);
            let Ability::Spell(e) = &a[0] else {
                panic!("{a:?}")
            };
            let Effect::Move { what, .. } = &e[0] else {
                panic!("{e:?}")
            };
            (
                what.filter.posts.clone(),
                what.filter.or.as_ref().unwrap().posts.clone(),
            )
        };
        // A spell has a controller (CR 601.2a), so an opponent's spell only.
        let (spell, permanent) = posts(
            "Return target spell or nonland permanent an opponent controls to its owner's hand.",
        );
        assert_eq!(spell, vec![Post::Controller(Player::AnOpponent)]);
        assert_eq!(spell, permanent);
        let (spell, permanent) = posts(
            "Return target spell or permanent with mana value 1 or greater to its owner's hand.",
        );
        assert!(!spell.is_empty() && spell == permanent);
        // A card in a graveyard has no controller and is in no other zone.
        let (spell, _) = posts(
            "Return target spell, nonland permanent, or card in a graveyard to its owner's hand.",
        );
        assert!(spell.is_empty());
        // With the article said again, what trails is the last kind's.
        let a = read(
            "Some Teachings",
            "Instant",
            "Search your library for an instant card or a card with flash, reveal it, put it into your hand, then shuffle.",
        );
        assert!(
            format!("{a:?}").contains("kind: Some(Card), posts: [], or: Some"),
            "{a:?}"
        );
    }

    #[test]
    fn the_settled_conventions_hold() {
        // CR 603.12 + 603.4: a reflexive trigger's "if" is an intervening if.
        let a = read(
            "Some Sigil",
            "Enchantment",
            "At the beginning of combat on your turn, mill a card. When you do, if there are four or more creature cards in your graveyard, put a +1/+1 counter on target creature you control.",
        );
        assert!(matches!(&a[0], Ability::Triggered { effect, .. }
            if matches!(&effect[1], Effect::WhenYouDoIf { then, .. } if matches!(then[0], Effect::PutCounters { .. }))));
        // "This process" is the whole ability: the land as well as the draw.
        let a = read(
            "Some Colossus",
            "Creature — Plant Beast",
            "When this creature enters, you may put a land card from your hand onto the battlefield tapped. If you do, draw a card and repeat this process.",
        );
        assert!(matches!(&a[0], Ability::Triggered { effect, .. }
            if matches!(&effect[..], [Effect::Process(v)] if matches!(&v[..], [Effect::May { .. }, Effect::IfYouDo(_)]))));
        // One delayed trigger per opponent (Chancellor of the Annex's ruling).
        let a = read(
            "Some Chancellor",
            "Creature — Phyrexian Advisor",
            "You may reveal this card from your opening hand. If you do, when each opponent casts their first spell of the game, counter that spell unless that player pays {1}.",
        );
        assert!(format!("{a:?}").contains("ForEach { order: Leading, each: Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Opponent)"), "{a:?}");
        assert!(
            format!("{a:?}").contains("DelayedWhen { event: Casts { who: That"),
            "{a:?}"
        );
        // A land subtype replaces land types only (CR 205.1a, 305.7).
        let a = read("Some Moon", "Enchantment", "Nonbasic lands are Mountains.");
        assert!(matches!(&a[0], Ability::Static(s)
            if matches!(&s[0], Static::Is { types: TypeSet::Subtypes(_), .. })));
        let a = read(
            "Some Shaper",
            "Creature — Merfolk Wizard",
            "When this creature enters, target land becomes an Island.",
        );
        assert!(
            format!("{a:?}").contains("keeps: AllButSubtypesOfSet"),
            "{a:?}"
        );
        // "becomes an artifact creature" keeps its other types (CR 205.1b).
        let a = read(
            "Some Karn",
            "Legendary Planeswalker — Karn",
            "+1: Until your next turn, up to one target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.",
        );
        assert!(format!("{a:?}").contains("keeps: OtherTypes"), "{a:?}");
    }

    #[test]
    fn a_keyword_after_a_list_of_kinds_is_the_last_kinds() {
        let what = |text: &str| {
            let a = read("Some Fall", "Instant", text);
            let Ability::Spell(e) = &a[0] else {
                panic!("{a:?}")
            };
            let Effect::Destroy { what, .. } = &e[0] else {
                panic!("{e:?}")
            };
            what.filter.clone()
        };
        let f = what("Destroy target artifact, battle, enchantment, or creature with flying.");
        assert_eq!(f.alts.len(), 3);
        assert!(f.posts.is_empty(), "{f:?}");
        let last = f.or.unwrap();
        assert_eq!(last.alts, vec![vec![Adj::Type("creature".into())]]);
        assert_eq!(last.posts, vec![Post::WithKeyword("flying".into())]);
        // A list of colors shares one kind, and the keyword holds of it.
        let f = what("Destroy target blue or black creature with flying.");
        assert!(f.or.is_none() && f.posts == vec![Post::WithKeyword("flying".into())]);
    }

    #[test]
    fn this_creature_or_a_commander_is_two_objects() {
        let a = read(
            "Some Enforcer",
            "Artifact Creature — Soldier",
            "Whenever this creature or a commander you control attacks alone, draw a card.",
        );
        let Ability::Triggered {
            trigger: Trigger::When(e),
            ..
        } = &a[0]
        else {
            panic!("{a:?}")
        };
        let Event::AttacksAlone { what: o, .. } = &**e else {
            panic!("{e:?}")
        };
        assert!(matches!(&o.quant, Quant::SelfOrA(me) if me.quant == Quant::SelfRef));
        assert_eq!(o.filter.kind, Some(Noun::Commander));
        let a = read(
            "Some Advocate",
            "Creature — Elf",
            "This creature and land creatures you control get +2/+2.",
        );
        assert!(format!("{a:?}").contains("quant: SelfAnd("), "{a:?}");
    }

    #[test]
    fn a_sentence_about_what_an_if_brought_in_is_the_ifs() {
        let a = read(
            "Some Triumph",
            "Sorcery",
            "Exile target creature or planeswalker. If that permanent's mana value was 3 or less, return it to the battlefield tapped under your control. Exile it at the beginning of the next end step.",
        );
        let Ability::Spell(e) = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(matches!(&e[1], Effect::If { then, .. } if then.len() == 2));
        // "Otherwise, put that card onto the battlefield. That creature
        // gains haste.": the creature is the other branch's.
        let a = read(
            "Some Raid",
            "Enchantment",
            "{2}{R}: Reveal the top card of your library. If it isn't a creature card, put it into your graveyard. Otherwise, put that card onto the battlefield. That creature gains haste. Sacrifice it at the beginning of the next end step.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(effect.last(), Some(Effect::Otherwise(then)) if then.len() == 3));
        // Two cases of one revealed card stay side by side.
        let a = read(
            "Some Satchel",
            "Artifact",
            "{2}, {T}: Reveal the top card of your library. If it's a creature card, create a 1/1 green Saproling creature token. If it's a land card, put that card onto the battlefield under your control.",
        );
        let Ability::Activated { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(effect.len(), 3, "{effect:?}");
    }

    #[test]
    fn a_reference_back_to_the_triggers_object_is_triggering_or_the_card() {
        let quants = |name: &str, ty: &str, text: &str| -> Vec<String> {
            let a = format!("{:?}", read(name, ty, text));
            a.match_indices("quant: ")
                .map(|(i, _)| {
                    a[i + 7..]
                        .trim_start_matches("Unresolved(")
                        .split([' ', ',', '(', ')'])
                        .next()
                        .unwrap()
                        .to_string()
                })
                .filter(|q| matches!(q.as_str(), "Antecedent" | "Triggering" | "SelfRef"))
                .collect()
        };
        // The event's object, in the intervening "if" and in the effect.
        assert_eq!(
            quants(
                "Some Magistrate",
                "Creature — Human",
                "Whenever another nontoken creature you control dies, if its mana value was 1 or greater, return that card to the battlefield under its owner's control.",
            ),
            ["Triggering", "Triggering", "Triggering"]
        );
        // The card named in a finished clause is what a bare "it" is.
        assert_eq!(
            quants(
                "Some Sahagin",
                "Creature — Merfolk",
                "Whenever you cast a noncreature spell, if at least four mana was spent to cast it, put a +1/+1 counter on this creature and it can't be blocked this turn.",
            ),
            ["Triggering", "SelfRef", "SelfRef"]
        );
        // In its own clause the card would be "itself".
        assert_eq!(
            quants(
                "Some Minefield",
                "Enchantment",
                "Whenever a creature attacks or blocks, this enchantment deals 2 damage to it.",
            ),
            ["SelfRef", "Triggering"]
        );
        // A revealed card is another object.
        assert_eq!(
            quants(
                "Some Predators",
                "Enchantment",
                "Whenever an opponent casts a spell, reveal the top card of your library. If it's a creature card, put it onto the battlefield.",
            ),
            ["Antecedent", "Antecedent"]
        );
        // "a spell that targets this creature" names two objects.
        assert_eq!(
            quants(
                "Some Trailblazer",
                "Creature — Cat",
                "Whenever you cast a spell that targets this creature, put a +1/+1 counter on it.",
            ),
            ["SelfRef", "Antecedent"]
        );
    }

    #[test]
    fn an_activated_abilitys_it_after_the_card_is_the_card() {
        let a = format!(
            "{:?}",
            read(
                "Some Figure",
                "Creature — Kithkin",
                "{R/W}{R/W}{R/W}: If this creature is a Spirit, it becomes a Kithkin Spirit Warrior with base power and toughness 4/4.",
            )
        );
        assert!(!a.contains("Antecedent"), "{a}");
        // "them" after the card and another object is both.
        let a = format!(
            "{:?}",
            read(
                "Some Battlements",
                "Land",
                "{3}{R}{R}, {T}: If you both own and control this land and a creature named Hanweir Garrison, exile them.",
            )
        );
        assert!(a.contains("Listed"), "{a}");
    }

    #[test]
    fn a_static_about_the_card_says_it_for_the_card() {
        for text in [
            "Some Thrasta has hexproof as long as it entered this turn.",
            "As long as this creature is attacking, it gets +2/+0.",
        ] {
            let a = format!("{:?}", read("Some Thrasta", "Creature — Dinosaur", text));
            assert!(!a.contains("Antecedent"), "{a}");
        }
        // Each land in turn, not one object ([trailing-if]).
        let a = format!(
            "{:?}",
            read(
                "Some Surge",
                "Enchantment",
                "Each land gets +2/+2 as long as it's a creature."
            )
        );
        assert!(
            a.contains("cond: Is { what: Objects { quant: Itself"),
            "{a}"
        );
    }

    #[test]
    fn one_object_with_the_same_name_shares_it_with_the_one_before() {
        let a = format!(
            "{:?}",
            read(
                "Some Bazaar",
                "Enchantment",
                "Whenever a player casts a spell, counter it if a card with the same name is in a graveyard or a nontoken permanent with the same name is on the battlefield.",
            )
        );
        // Both comparands and the countered spell are the spell cast.
        assert_eq!(
            a.matches("SameNameAs(Objects { quant: Unresolved(Triggering)")
                .count(),
            2,
            "{a}"
        );
        assert!(
            a.contains("Counter { what: Objects { quant: Unresolved(Triggering)"),
            "{a}"
        );
        // Several objects share it with one another.
        let a = format!(
            "{:?}",
            read(
                "Some Atlas",
                "Artifact",
                "{2}, {T}: Draw a card. Activate only if you control three or more lands with the same name.",
            )
        );
        assert!(a.contains("SameName]") || a.contains("SameName,"), "{a}");
    }

    #[test]
    fn a_size_alone_keeps_every_type() {
        let a = read(
            "Some Square",
            "Instant",
            "Target creature has base power and toughness 4/4 until end of turn.",
        );
        assert!(format!("{a:?}").contains("keeps: OtherTypes"), "{a:?}");
        assert_eq!(Keeps::implied_by(&[]), Keeps::OtherTypes);
        // A color is no type: "becomes black", "becomes a blue Serpent".
        assert_eq!(
            Keeps::implied_by(&[Adj::Color(Color::Black)]),
            Keeps::OtherTypes
        );
        assert_eq!(
            Keeps::implied_by(&[Adj::Color(Color::Blue), Adj::Subtype("serpent".into())]),
            Keeps::AllButSubtypesOfSet
        );
    }

    #[test]
    fn mana_of_any_type_is_not_mana_of_any_color() {
        let text = |kind: &str| {
            format!(
                "Exile the top card of your library. You may cast that card this turn, and you may spend mana as though it were mana of any {kind} to cast that spell."
            )
        };
        let ty = format!("{:?}", read("Some Robbery", "Sorcery", &text("type")));
        let color = format!("{:?}", read("Some Robbery", "Sorcery", &text("color")));
        assert!(ty.contains("SpendAsAnyType"), "{ty}");
        assert!(color.contains("SpendAsAnyColor"), "{color}");
    }

    #[test]
    fn spend_mana_of_one_type_as_any_color() {
        let one = |text: &str| format!("{:?}", read("Some Card", "Artifact", text));
        // [spend-mana-of-type]: which mana, and no use said is any cost.
        let a = one("You may spend colorless mana as though it were mana of any color.");
        assert!(
            a.contains("SpendAsAnyColor { mana: Some(Colorless), uses: [] }"),
            "{a}"
        );
        let a = one(
            "You may spend blue mana as though it were mana of any color to pay the activation costs of this artifact's abilities.",
        );
        assert!(
            a.contains("mana: Some(Blue), uses: [ActivateAbilityOf(Objects { quant: SelfRef"),
            "{a}"
        );
        // Near misses: "multicolored" is no type of mana (CR 106.1b), and
        // "those abilities" says no object whose abilities they are.
        for text in [
            "You may spend multicolored mana as though it were mana of any color.",
            "You may spend mana as though it were mana of any color to activate those abilities.",
        ] {
            let lines = read_face_unresolved(
                &Face {
                    name: "Some Card",
                    type_line: "Artifact",
                    text,
                },
                "Some Card",
            );
            assert!(lines[0].parsed.is_err(), "{text}");
        }
    }

    #[test]
    fn lands_dont_untap_during_their_own_controllers_untap_steps() {
        let one = |text: &str| format!("{:?}", read("Some Card", "Enchantment", text));
        // [with-non-mana-ability]: the ability's kind, not the land's.
        let a = one(
            "Each land with an activated ability that isn't a mana ability doesn't untap during its controller's untap step.",
        );
        assert!(
            a.contains("posts: [WithNonManaAbilityOf(Activated)]"),
            "{a}"
        );
        // Near miss: another kind of ability is no mana ability's test.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Enchantment",
                text: "Lands with activated abilities that aren't loyalty abilities can't block.",
            },
            "Some Card",
        );
        if let Ok(a) = &lines[0].parsed {
            assert!(!format!("{a:?}").contains("WithNonManaAbilityOf"), "{a:?}");
        }
        // [doesnt-untap-their-controllers]: each land in its own
        // controller's untap step.
        let a = one("Nonbasic lands don't untap during their controllers' untap steps.");
        assert!(a.contains("DoesntUntap(ControllerOf("), "{a}");
        // Near miss: an owner's untap step is another player's for a land
        // someone else controls, and stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Enchantment",
                text: "Nonbasic lands don't untap during their owners' untap steps.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn land_or_nonland_and_a_card_of_the_chosen_kind() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // [land-or-nonland].
        let a = one(
            "Sorcery",
            "Choose land or nonland. Reveal cards from the top of your library until you reveal a card of the chosen kind. Put that card into your hand and the rest on the bottom of your library in a random order.",
        );
        assert!(
            a.contains("Choose(LandOrNonland)") && a.contains("posts: [OfChosenKind]"),
            "{a}"
        );
        let a = one("Sorcery", "Choose land or creature. Draw a card.");
        assert!(!a.contains("LandOrNonland"), "{a}");
        // [may-instead]: the reveal's rest belongs to the option.
        let a = one(
            "Enchantment",
            "If you would draw a card, you may instead choose land or nonland and reveal cards from the top of your library until you reveal a card of the chosen kind. Put that card into your hand and put all other cards revealed this way on the bottom of your library in any order.",
        );
        assert!(
            a.contains("instead: [May { who: You, then: [Choose(LandOrNonland), UntilFound"),
            "{a}"
        );
        // Near miss: a sentence after an option that reveals nothing is
        // not part of it.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Enchantment",
                text: "If you would draw a card, you may instead mill a card. Draw a card.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn the_first_spell_you_cast_during_each_of_your_turns() {
        // [nth-during-turns], "you cast" after the filter (Momo).
        let a = format!(
            "{:?}",
            read(
                "Some Card",
                "Creature — Lemur",
                "The first non-Lemur creature spell with flying you cast during each of your turns costs {1} less to cast.",
            )
        );
        assert!(
            a.contains("NthDuringTurns { n: 1, of: You, turns: You }"),
            "{a}"
        );
        // Near miss: no turn set names an upkeep.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Creature — Lemur",
                text: "The first creature spell with flying you cast during each opponent's upkeep costs {1} less to cast.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn round_ten_templates() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // A loyalty cost in brackets inside quotes.
        let a = one(
            "Enchantment",
            "Planeswalkers you control have \"[+1]: Add {R}.\"",
        );
        assert!(a.contains("Loyalty { change: N(1)"), "{a}");
        // Crewing and saddling as though bigger.
        let a = one(
            "Creature — Human Pilot",
            "This creature saddles Mounts and crews Vehicles as though its power were 2 greater.",
        );
        assert!(
            a.contains("PowerGreaterFor") && a.contains("\"saddle\"") && a.contains("\"crew\""),
            "{a}"
        );
        // The size after the types, and what the same effect adds.
        let a = one(
            "Instant",
            "Until end of turn, target artifact or creature becomes an artifact creature with base power and toughness 4/4 and gains flying.",
        );
        assert!(
            a.contains("pt: Some(Pt { power: N(4), toughness: N(4)")
                && a.contains("gains: [Keyword { name: \"flying\""),
            "{a}"
        );
    }

    #[test]
    fn round_eleven_templates() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // Keywords and quoted abilities after one "gains", each ability its
        // own grant to the same object for the same duration.
        let a = one(
            "Instant",
            "Until end of turn, target creature gains reach, hexproof, and \"Whenever this creature becomes tapped, draw a card.\"",
        );
        assert!(
            a.contains("gains: [Keyword { name: \"reach\"")
                && a.matches("GrantAbility").count() == 1,
            "{a}"
        );
        // A copy's exception with a keyword and an ability.
        let a = one(
            "Instant",
            "Create a token that's a copy of target creature you control, except it has haste and \"At the beginning of the end step, sacrifice this token.\"",
        );
        assert!(
            a.contains("Has { keywords: [Keyword { name: \"haste\""),
            "{a}"
        );
        // [copy-is-with]: what the copy is, then the keywords it has; two
        // colors joined by "and" are both the copy's.
        let a = one(
            "Artifact",
            "{6}: Create a token that's a copy of target creature card exiled with this artifact, except it's a 6/6 green Dinosaur creature with trample. Activate only as a sorcery.",
        );
        assert!(
            a.contains("Is { pt: Some(")
                && a.contains("Has { keywords: [Keyword { name: \"trample\""),
            "{a}"
        );
        let a = one(
            "Artifact — Vehicle",
            "You may have this Vehicle enter as a copy of a creature an opponent controls, except it's a Vehicle artifact with crew 3 and it loses all other card types.",
        );
        assert!(
            a.contains("Has { keywords: [Keyword { name: \"crew\"") && !a.contains("Loses"),
            "{a}"
        );
        let a = one(
            "Legendary Planeswalker — Grist",
            "−6: For each creature card in your graveyard, create a token that's a copy of it, except it's a 1/1 black and green Insect.",
        );
        assert!(
            a.contains("adjs: [Color(Black), Color(Green), Subtype(\"insect\")]"),
            "{a}"
        );
        // Near misses: "with" before no keyword is no `Has` (eternalize's
        // "with no mana cost" is reminder text), and "and" before no color
        // starts the next exception.
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Create a token that's a copy of target creature card in your graveyard, except it's a 4/4 black Zombie with no mana cost.",
        };
        assert!(read_face_unresolved(&face, "Some Card")[0].parsed.is_err());
        let a = one(
            "Sorcery",
            "Create a token that's a copy of target creature card in your graveyard, except it's a 1/1 black Insect and it has flying.",
        );
        assert!(
            a.contains("adjs: [Color(Black), Subtype(\"insect\")]")
                && a.contains("Has { keywords: [Keyword { name: \"flying\""),
            "{a}"
        );
        // [repeated-mana-symbol]: Jegantha's companion condition.
        let a = one(
            "Legendary Creature — Elemental Elk",
            "Companion — No card in your starting deck has more than one of the same mana symbol in its mana cost.",
        );
        assert!(
            a.contains("RepeatedManaSymbol") && a.contains("op: Eq, value: N(0)"),
            "{a}"
        );
        // Near miss: "no card" before another predicate is not read.
        let face = Face {
            name: "Some Card",
            type_line: "Legendary Creature — Elemental Elk",
            text: "Companion — No card in your starting deck has more than one mana symbol in its mana cost.",
        };
        assert!(read_face_unresolved(&face, "Some Card")[0].parsed.is_err());
        // [or-comma]: "Tap all …, or untap all …" is one choice of two.
        let a = one(
            "Sorcery",
            "Tap all untapped creatures target player controls, or untap all tapped creatures that player controls.",
        );
        assert!(a.contains("Or([Tap(") && a.contains("Untap("), "{a}");
        // Near miss: after ", or" a player's verb is no second option.
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Tap all untapped creatures target player controls, or that player draws a card.",
        };
        let near = read_face_unresolved(&face, "Some Card");
        assert!(near[0]
            .parsed
            .as_ref()
            .map_or(true, |a| !format!("{a:?}").contains("Or([")),);
        // [becomes-with-loses]: what it loses after the quoted ability.
        let a = one(
            "Legendary Planeswalker — Vraska",
            "−2: Target creature becomes a Treasure artifact with \"{T}, Sacrifice this artifact: Add one mana of any color\" and loses all other card types and abilities.",
        );
        assert!(
            a.contains("GrantAbility") && a.contains("Loses { what") && a.contains("of: Abilities"),
            "{a}"
        );
        // Near miss: "and loses" before no "all" is not this rule's.
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Target creature becomes a Treasure artifact with \"{T}, Sacrifice this artifact: Add one mana of any color\" and loses flying.",
        };
        let near = read_face_unresolved(&face, "Some Card");
        assert!(near[0]
            .parsed
            .as_ref()
            .map_or(true, |a| !format!("{a:?}").contains("Loses")),);
        // [no-x-on-battlefield]: "no creatures are on the battlefield" is
        // the count at zero.
        let a = one(
            "Enchantment",
            "At the beginning of the end step, if no creatures are on the battlefield, sacrifice this enchantment.",
        );
        assert!(
            a.contains("posts: [In(Battlefield)]") && a.contains("op: Eq, value: N(0)"),
            "{a}"
        );
        // Near miss: a filter that already names a zone is not this rule's.
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "At the beginning of the end step, if no creature cards in your graveyard are on the battlefield, sacrifice this enchantment.",
        };
        assert!(read_face_unresolved(&face, "Some Card")[0].parsed.is_err());
        // [passive-reveal-put]: Wheel of Sun and Moon.
        let a = one(
            "Enchantment — Aura",
            "Enchant player\nIf a card would be put into enchanted player's graveyard from anywhere, instead that card is revealed and put on the bottom of that player's library.",
        );
        assert!(
            a.contains("Reveal { who: You") && a.contains("to: BottomOfLibrary(That)"),
            "{a}"
        );
        // Near miss: a described object, not a reference, is no passive of
        // this effect's.
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "If a card would be put into your graveyard from anywhere, instead a card is revealed and put on the bottom of your library.",
        };
        let near = read_face_unresolved(&face, "Some Card");
        assert!(near[0]
            .parsed
            .as_ref()
            .map_or(true, |a| !format!("{a:?}").contains("Reveal")),);
        // [ignore-this-effect]: Leonin Arbiter (CR 116.2d).
        let a = one(
            "Creature — Cat Cleric",
            "Players can't search libraries. Any player may pay {2} for that player to ignore this effect until end of turn.",
        );
        assert!(
            a.contains("IgnoreThisEffect { who: Each, cost: [Mana(")
                && a.contains("dur: UntilEndOfTurn"),
            "{a}"
        );
        // Near miss: ignoring the effect for someone else is not read.
        let face = Face {
            name: "Some Card",
            type_line: "Creature — Cat Cleric",
            text: "Players can't search libraries. Any player may pay {2} for you to ignore this effect until end of turn.",
        };
        assert!(read_face_unresolved(&face, "Some Card")[0].parsed.is_err());
        // A quoted ability in a list ends at the list's comma.
        let a = one(
            "Artifact — Equipment",
            "Equipped creature gets +1/+1, has \"Whenever this creature attacks, you gain 1 life,\" and is a Cleric in addition to its other types.",
        );
        assert!(a.contains("HasAbility") && a.contains("AlsoIs"), "{a}");
        // No "you may": the caster chooses both.
        let a = one(
            "Instant",
            "Choose one. If this spell was cast using teamwork, choose both instead.\n• Draw a card.\n• Scry 2.",
        );
        assert!(a.contains("may: false"), "{a}");
        let a = one(
            "Creature — Rogue",
            "When this creature enters, you may cast target instant card from a graveyard, and mana of any type can be spent to cast that spell.",
        );
        assert!(a.contains("SpendAsAnyType"), "{a}");
        // "activate only" said once for two limits.
        let a = one(
            "Artifact",
            "{T}: Copy target activated or triggered ability you control from an artifact source. Activate only during your turn and only once each turn.",
        );
        assert!(
            a.contains("[[Ability(Activated)], [Ability(Triggered)]]")
                && a.contains("FromSource([Type(\"artifact\")])")
                && a.contains("limits: [OnlyDuringYourTurn, TimesPerTurn(1)]"),
            "{a}"
        );
    }

    #[test]
    fn round_eleven_delayed_and_flash_templates() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        let a = one(
            "Artifact",
            "{T}: When you next cast an instant or sorcery spell this turn, copy that spell. You may choose new targets for the copy.",
        );
        assert!(
            a.contains("DelayedNext { event: Casts") && a.contains("dur: ThisTurn"),
            "{a}"
        );
        let a = one(
            "Creature — Bird",
            "Whenever you cast a spell during an opponent's turn, surveil 1.\nWhenever you gain life for the first time each turn, draw a card.",
        );
        assert!(
            a.contains("OpponentsTurn") && a.contains("FirstTimeEachTurn(GainsLife"),
            "{a}"
        );
        let a = one(
            "Creature — Human",
            "You may cast this spell as though it had flash if you pay {2} more to cast it.\nYou may cast this spell as though it had flash if you control a Human.",
        );
        assert!(
            a.contains("CastAsThoughFlashFor")
                && a.contains("If { order: Trailing, cond: YouControl"),
            "{a}"
        );
        let a = one(
            "Sorcery",
            "Return up to three target creature cards with total mana value 3 or less from your graveyard to the battlefield.",
        );
        assert!(a.contains("Total(Compare { stat: ManaValue"), "{a}");
        let a = one(
            "Instant",
            "Target creature you control gets +1/+0 until end of turn and can't be blocked this turn.",
        );
        assert!(a.contains("Modify") && a.contains("Restrict"), "{a}");
    }

    #[test]
    fn round_eleven_measures_and_the_card_by_its_noun() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        let a = one(
            "Creature — Human Monk",
            "Firebending X, where X is this creature's power.\nAt the beginning of your end step, if an opponent lost life this turn, target opponent loses X life, where X is the amount of life you gained this turn.",
        );
        assert!(
            a.contains("param: Some(N(PowerOf")
                && a.contains("DidThisTurn(LosesLife(AnOpponent))")
                && a.contains("LifeGainedThisTurn(You)"),
            "{a}"
        );
        let a = one(
            "Creature — Elemental",
            "Converge — This creature enters with a +1/+1 counter on it for each color of mana spent to cast it.",
        );
        assert!(a.contains("n: ColorsOfManaSpentToCast"), "{a}");
        let a = one(
            "Creature — Dinosaur",
            "Whenever this creature attacks, Dinosaurs you control other than this creature get +1/+1 until end of turn.",
        );
        assert!(a.contains("OtherThanSelf"), "{a}");
        let a = one(
            "Creature — Spirit",
            "This creature can't block or be blocked by creatures with power 2 or greater.",
        );
        assert!(
            a.contains("CantBlockAny") && a.contains("CantBeBlockedBy"),
            "{a}"
        );
    }

    #[test]
    fn other_than_after_a_bare_type_is_a_post_and_the_granter_stays_named() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // [other-than-after-type]: Lord of the Pit.
        let a = one(
            "Creature — Demon",
            "At the beginning of your upkeep, sacrifice a creature other than this creature.",
        );
        assert!(
            a.contains("alts: [[Type(\"creature\")]], kind: None, posts: [OtherThanSelf]"),
            "{a}"
        );
        // Near miss: "other" not before "than" is still the state word.
        let a = one(
            "Creature — Demon",
            "At the beginning of your upkeep, each other creature gets -1/-1 until end of turn.",
        );
        assert!(
            a.contains("[State(Other), Type(\"creature\")]") && !a.contains("OtherThan"),
            "{a}"
        );
        // Dire Flail: "~" in the granted ability is the Equipment.
        let a = one(
            "Artifact — Equipment",
            "Equipped creature has \"Whenever this creature attacks, you may sacrifice an artifact other than Some Card.\"",
        );
        assert!(
            a.contains("OtherThanObject(Objects { quant: Granter"),
            "{a}"
        );
        // Near miss: "this creature" in the same quote is the ability's own
        // source.
        let a = one(
            "Artifact — Equipment",
            "Equipped creature has \"Whenever this creature attacks, you may sacrifice an artifact other than this creature.\"",
        );
        assert!(
            a.contains("posts: [OtherThanSelf]") && !a.contains("Granter"),
            "{a}"
        );
    }

    #[test]
    fn cast_it_from_a_zone_and_as_an_adventure() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // [cast-it-from]: Oskar.
        let a = one(
            "Legendary Creature — Human Rogue",
            "Whenever you discard a nonland card, you may cast it from your graveyard.",
        );
        assert!(
            a.contains("verb: Cast, what: Objects { quant: Unresolved")
                && a.contains("posts: [CastFrom(Graveyard(You))]"),
            "{a}"
        );
        // Near miss: "from" before what is no zone stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Legendary Creature — Human Rogue",
                text: "Whenever you discard a nonland card, you may cast it from among them.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
        // Mosswood Dreadknight: cast as an Adventure (CR 716.3).
        let a = one(
            "Creature — Zombie Knight",
            "When this creature dies, you may cast it from your graveyard as an Adventure until the end of your next turn.",
        );
        assert!(
            a.contains("verb: CastAsAdventure") && a.contains("dur: UntilEndOfYourNextTurn"),
            "{a}"
        );
        // Near miss: only a cast is "as an Adventure"; a play stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Creature — Zombie Knight",
                text: "When this creature dies, you may play it from your graveyard as an Adventure until the end of your next turn.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn prevent_source_active() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // Gideon of the Trials: "damage target permanent would deal", the
        // source alone, "that" left out ([prevent-source-active]).
        let a = one(
            "Legendary Planeswalker — Gideon",
            "+1: Until your next turn, prevent all damage target permanent would deal.",
        );
        assert!(
            a.contains(
                "Prevent { combat_only: false, n: None, to: None, by: Some(Objects { quant: Target"
            ) && a.contains("dur: UntilYourNextTurn"),
            "{a}"
        );
        // Haze Frog: "combat", and "that" said.
        let a = one(
            "Creature — Frog",
            "When this creature enters, prevent all combat damage that other creatures would deal this turn.",
        );
        assert!(
            a.contains(
                "Prevent { combat_only: true, n: None, to: None, by: Some(Objects { quant: Plural"
            ),
            "{a}"
        );
        // Near miss: only "all" damage is said actively; "the next 3 damage
        // target creature would deal" stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Instant",
                text: "Prevent the next 3 damage target creature would deal this turn.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn damage_life_floor() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // Worship: a replacement while a condition holds ([damage-life-floor]).
        let a = one(
            "Enchantment",
            "If you control a creature, damage that would reduce your life total to less than 1 reduces it to 1 instead.",
        );
        assert!(
            a.contains("Static([If {")
                && a.contains("then: [DamageLifeFloor { who: You, floor: 1 }]"),
            "{a}"
        );
        // Angel's Grace: for a duration said first.
        let a = one(
            "Instant",
            "Until end of turn, damage that would reduce your life total to less than 1 reduces it to 1 instead.",
        );
        assert!(
            a.contains("DamageLifeFloor { who: You, floor: 1, dur: UntilEndOfTurn }"),
            "{a}"
        );
        // Near miss: a floor said as two numbers is no floor; it stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Enchantment",
                text: "Damage that would reduce your life total to less than 1 reduces it to 2 instead.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn doesnt_untap_next_of() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // Cinder Marsh: your next untap step, not its controller's
        // ([doesnt-untap-next-of]).
        let a = one(
            "Land",
            "{T}: Add {B} or {R}. This land doesn't untap during your next untap step.",
        );
        assert!(a.contains("rule: DoesntUntapNextOf(You)"), "{a}");
        // Misstep: the player the sentence named.
        let a = one(
            "Sorcery",
            "Creatures target player controls don't untap during that player's next untap step.",
        );
        assert!(a.contains("rule: DoesntUntapNextOf(That)"), "{a}");
        // Near miss: a bare "their" says no one player's step; it stays
        // unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Sorcery",
                text: "Tap all creatures. They don't untap during their next untap step.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn type_of_choice() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // Jinx: a basic land type picked on resolution replaces the land's
        // land types ([type-of-choice]).
        let a = one(
            "Instant",
            "Target land becomes the basic land type of your choice until end of turn.",
        );
        assert!(
            a.contains("types: [SubtypeOfChoice { set: BasicLand, who: You }]")
                && a.contains("keeps: AllButSubtypesOfSet"),
            "{a}"
        );
        // Mistform Dreamer: a creature type.
        let a = one(
            "Creature — Illusion",
            "{1}: This creature becomes the creature type of your choice until end of turn.",
        );
        assert!(
            a.contains("SubtypeOfChoice { set: Creature, who: You }"),
            "{a}"
        );
        // Near miss: "land type" without "basic" is a wider set the node
        // doesn't name; it stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Instant",
                text: "Target land becomes the land type of your choice until end of turn.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn opponents_of() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        // Standstill: the caster's opponents ([opponents-of]).
        let a = one(
            "Enchantment",
            "When a player casts a spell, sacrifice this enchantment. If you do, each of that player's opponents draws three cards.",
        );
        assert!(
            a.contains("Draw { who: EachOpponentOf(That), n: N(3) }"),
            "{a}"
        );
        // Near miss: "each of your opponents" is each opponent, not this
        // node ([each-of-your-opponents]).
        let b = one("Sorcery", "Each of your opponents draws a card.");
        assert!(
            b.contains("Draw { who: EachOpponent, n: N(1) }") && !b.contains("EachOpponentOf"),
            "{b}"
        );
    }

    #[test]
    fn round_eleven_anchor_words_and_turn_counts() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        let a = one(
            "Enchantment",
            "As this enchantment enters, choose Khans or Dragons.\n• Khans — At the beginning of combat on your turn, put two +1/+1 counters on target creature you control.\n• Dragons — At the beginning of combat on each opponent's turn, tap target creature that player controls.",
        );
        assert!(
            a.starts_with("[Anchored")
                && a.contains("word: \"dragons\"")
                && a.contains("Combat(EachOpponent)"),
            "{a}"
        );
        let a = one(
            "Creature — Bird",
            "This creature gets +2/+0 as long as you've drawn two or more cards this turn.\nAt the beginning of your end step, if a creature died under your control this turn, draw a card.",
        );
        assert!(
            a.contains("CardsDrawnThisTurn(You)")
                && a.contains("posts: [Controller(You)], or: None } }))"),
            "{a}"
        );
        let a = one(
            "Artifact",
            "Activated abilities of artifacts you control cost {1} less to activate.",
        );
        assert!(a.contains("AbilityCostChange { kind: Activated"), "{a}");
        let a = one(
            "Sorcery",
            "Exile cards from the top of your library until you exile a nonland card. You may cast that card this turn.",
        );
        assert!(a.contains("UntilFound { who: You"), "{a}");
    }

    #[test]
    fn round_eleven_entering_conditions_and_halves() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        let a = one(
            "Creature — Human",
            "Raid — This creature enters with a +1/+1 counter on it if you attacked this turn.\nThis creature enters with a divinity counter on it if you cast it from your hand.",
        );
        assert!(a.contains("cond: YouAttackedThisTurn"), "{a}");
        assert!(
            a.contains("YouCastItFrom { what: Objects { quant: SelfRef"),
            "{a}"
        );
        let a = one(
            "Creature — Wall",
            "{W}: This creature can attack this turn as though it didn't have defender.\nWhen this creature dies, if it had a -1/-1 counter on it, draw a card.",
        );
        assert!(
            a.contains("AttacksDespiteDefender, dur: ThisTurn")
                && a.contains("Past(HasCounter { what: Objects { quant: SelfRef"),
            "{a}"
        );
        let a = one(
            "Sorcery",
            "Any number of target players each mill two cards. Target opponent loses half their life, rounded up.",
        );
        assert!(
            a.contains("Mill { who: AnyNumberOfTarget")
                && a.contains("Half { of: LifeTotal(That), round_up: true }"),
            "{a}"
        );
    }

    #[test]
    fn round_eleven_ranges_and_past_events() {
        let one = |ty: &str, text: &str| format!("{:?}", read("Some Card", ty, text));
        let a = one(
            "Sorcery",
            "Distribute three +1/+1 counters among one, two, or three target creatures you control.",
        );
        assert!(a.contains("Between(1, 3)"), "{a}");
        let a = one(
            "Creature — Human",
            "When this creature enters, exile up to two target cards from a single graveyard.\nAt the beginning of your end step, if a card left your graveyard this turn, draw a card.",
        );
        assert!(
            a.contains("SingleGraveyard") && a.contains("Leaves { what: Objects { quant: One"),
            "{a}"
        );
        let a = one(
            "Artifact",
            "{2}, {T}: Tap target creature. This ability costs {1} less to activate if you control a creature with a +1/+1 counter on it.",
        );
        assert!(a.contains("cond: Some(YouControl"), "{a}");
        let a = one(
            "Sorcery",
            "Each player sacrifices a creature of their choice. If you sacrificed a creature this way, draw a card.",
        );
        assert!(a.contains("ThisWay(Sacrifices { who: You"), "{a}");
    }

    #[test]
    fn hero_is_a_creature_type() {
        let a = read(
            "Some Assembly",
            "Enchantment",
            "Heroes you control get +2/+2.",
        );
        let s = format!("{a:?}");
        assert!(
            s.contains("Subtype(\"hero\")") && !s.contains("Type(\"hero\")"),
            "{s}"
        );
    }

    #[test]
    fn protection_from_two_qualities_is_two_protection_abilities() {
        let a = read(
            "Some Riftwalker",
            "Creature — Fox Wizard",
            "Protection from Spirits and from Arcane",
        );
        // CR 702.16g: shorthand for two separate abilities.
        assert!(matches!(&a[0], Ability::Keywords(ks)
            if ks.len() == 2 && ks.iter().all(|k| k.name == "protection")));
    }

    #[test]
    fn colors_before_a_list_of_kinds_hold_of_every_kind() {
        let a = read(
            "Some Sanctifier",
            "Creature — Human Cleric",
            "If a black or red permanent, spell, or card not on the battlefield would be put into a graveyard, exile it instead.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        let Static::Replacement { event, .. } = &s[0] else {
            panic!("{s:?}")
        };
        let Event::PutInto { what, .. } = &**event else {
            panic!("{event:?}")
        };
        let colors = vec![vec![Adj::Color(Color::Black)], vec![Adj::Color(Color::Red)]];
        let spell = what.filter.or.as_deref().unwrap();
        let card = spell.or.as_deref().unwrap();
        assert_eq!(what.filter.alts, colors);
        assert_eq!(spell.alts, colors);
        assert_eq!(card.alts, colors);
        assert_eq!(card.posts, vec![Post::NotIn(Zone::Battlefield)]);
    }

    #[test]
    fn a_zone_after_a_list_holds_of_each_card_but_not_of_other_kinds() {
        let zone_of = |text: &str| {
            let a = read("Some Ending", "Sorcery", text);
            let Ability::Spell(e) = &a[0] else {
                panic!("{a:?}")
            };
            match &e[0] {
                Effect::Move { what, .. } => what.filter.clone(),
                e => panic!("{e:?}"),
            }
        };
        let both = zone_of("Return target Dragon creature card or Ugin planeswalker card from your graveyard to your hand.");
        assert_eq!(both.posts, vec![Post::In(Zone::Graveyard(Player::You))]);
        // A spell is on the stack and a permanent on the battlefield, so "in
        // a graveyard" is the card's alone.
        let last = zone_of(
            "Return target spell, nonland permanent, or card in a graveyard to its owner's hand.",
        );
        assert!(last.posts.is_empty(), "{last:?}");
    }

    #[test]
    fn cards_you_dont_own_are_not_cards_your_opponents_own() {
        let posts = |text: &str| {
            let a = read("Some Thief", "Creature — Human Rogue", text);
            format!("{a:?}")
        };
        // In Two-Headed Giant a teammate owns cards that are neither.
        assert!(
            posts("Whenever you cast a spell you don't own, draw a card.")
                .contains("NotOwnedBy(You)")
        );
        assert!(
            posts("Whenever you cast a spell your opponents own, draw a card.")
                .contains("Owner(EachOpponent)")
        );
    }

    #[test]
    fn a_legendary_x_the_y_calls_itself_x() {
        let a = read(
            "Gideon the Oathless",
            "Legendary Creature — Human Mercenary",
            "Whenever a creature an opponent controls enters, Gideon deals 1 damage to that player.",
        );
        assert!(matches!(&a[0], Ability::Triggered { effect, .. }
            if matches!(&effect[0], Effect::Damage { source: Some(s), .. } if s.quant == Quant::SelfRef)));
    }

    #[test]
    fn a_first_name_that_is_a_subtype_stays_the_subtype() {
        let face = Face {
            name: "Dragon Cultist",
            type_line: "Legendary Enchantment — Background",
            text:
                "When this enchantment enters, create a 4/4 red Dragon creature token with flying.",
        };
        let lines = read_face_unresolved(&face, face.name);
        assert!(
            lines[0].text.contains("red Dragon creature token"),
            "{}",
            lines[0].text
        );
    }

    #[test]
    fn a_passive_token_doubler_names_no_creator() {
        let a = read(
            "Some Dominus",
            "Creature — Phyrexian Dragon",
            "If one or more tokens would be created under your control, twice that many of those tokens are created instead.",
        );
        let Ability::Static(s) = &a[0] else {
            panic!("{a:?}")
        };
        assert!(matches!(
            &s[0],
            Static::Replacement { event, instead }
                if matches!(**event, Event::Creates { by: Actor::Passive, under: Some(Player::You), .. })
                && matches!(&instead[0], Effect::CreateThose { by: Actor::Passive, n: Amount::Twice(_), .. })
        ));
    }
}

#[cfg(test)]
mod round_nine {
    use super::*;
    use ast::*;

    fn read(type_line: &str, text: &str) -> Vec<Ability> {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face_unresolved(&face, "Some Card")
            .into_iter()
            .map(|l| match l.parsed {
                Ok(a) => a,
                Err(b) => panic!("{}: broke at {:?} after {:?}", l.text, b.at, b.read),
            })
            .collect()
    }

    #[test]
    fn max_speed_is_a_keyword_that_grants_an_ability_not_an_ability_word() {
        let a = read(
            "Artifact",
            "Start your engines!\nMax speed — {T}: Add {C}{C}.",
        );
        assert_eq!(
            a[0],
            Ability::Keywords(vec![Keyword {
                name: "start your engines!".into(),
                param: None
            }])
        );
        assert!(
            matches!(&a[1], Ability::KeywordOn { keyword: Prefix::MaxSpeed, ability } if matches!(**ability, Ability::Activated { .. }))
        );
    }

    #[test]
    fn a_saga_chapter_may_carry_a_flavour_word_but_choose_one_is_a_mode() {
        let a = read(
            "Enchantment Creature — Saga Bird",
            "I — Crescent Fang — Draw a card.\nII — Choose one —\n• Draw a card.\n• Discard a card.",
        );
        assert!(matches!(&a[0], Ability::Chapter { effect, .. }
            if matches!(&effect[..], [Effect::Labelled { label, .. }] if label == "crescent fang")));
        assert!(matches!(&a[1], Ability::Chapter { effect, .. }
            if matches!(&effect[..], [Effect::Modal { .. }])));
    }

    #[test]
    fn a_lander_is_a_predefined_artifact_token() {
        let a = read("Sorcery", "Create a Lander token.");
        assert!(matches!(&a[0], Ability::Spell(e)
            if matches!(&e[0], Effect::Create { token, .. } if token.named.as_deref() == Some("lander"))));
    }

    #[test]
    fn speed_is_an_amount_and_max_speed_a_condition() {
        let a = read(
            "Creature — God",
            "This creature can't attack or block unless you have max speed.\nOther creatures you control get +X/+0, where X is your speed.",
        );
        assert!(format!("{:?}", a[0]).contains("MaxSpeed(You)"));
        assert!(format!("{:?}", a[1]).contains("Speed(You)"));
    }
}

#[cfg(test)]
mod round_nine_b {
    use super::*;
    use ast::*;

    fn read(type_line: &str, text: &str) -> Vec<Ability> {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face_unresolved(&face, "Some Card")
            .into_iter()
            .map(|l| match l.parsed {
                Ok(a) => a,
                Err(b) => panic!("{}: broke at {:?} after {:?}", l.text, b.at, b.read),
            })
            .collect()
    }

    #[test]
    fn exhaust_and_power_up_are_keywords_on_their_activated_ability() {
        let a = read(
            "Creature — Robot",
            "Exhaust — {2}{G}{G}: Put two +1/+1 counters on this creature.\nPower-up — {4}{W}: Draw a card.",
        );
        assert!(
            matches!(&a[0], Ability::KeywordOn { keyword: Prefix::Exhaust, ability } if matches!(**ability, Ability::Activated { .. }))
        );
        assert!(matches!(
            &a[1],
            Ability::KeywordOn {
                keyword: Prefix::PowerUp,
                ..
            }
        ));
    }

    #[test]
    fn also_after_a_leading_if_leaves_no_node() {
        let a = read(
            "Sorcery",
            "Draw a card. If you control a Wizard, also put a +1/+1 counter on each creature you control.",
        );
        let s = format!("{a:?}");
        assert!(s.contains("If { order: Leading"), "{s}");
        assert!(s.contains("PutCounters"), "{s}");
        // Near miss: after a leading "instead" the clause replaces what came
        // before, and "also" can't add to it.
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Draw a card. If you control a Wizard, instead also draw two cards.",
        };
        let l = read_face_unresolved(&face, "Some Card");
        let s = format!("{:?}", l[0].parsed.as_ref().ok());
        assert!(!s.contains("Instead"), "{s}");
    }

    #[test]
    fn damage_isnt_removed_during_cleanup() {
        let a = read(
            "Creature — Turtle",
            "Damage isn't removed from this creature during cleanup steps.",
        );
        assert!(
            matches!(&a[0], Ability::Static(s) if matches!(&s[..], [Static::DamageNotRemoved(_)])),
            "{a:?}"
        );
        // Near miss: with no step said, nothing says when it isn't removed.
        let face = Face {
            name: "Some Card",
            type_line: "Creature — Turtle",
            text: "Damage isn't removed from this creature.",
        };
        let l = read_face_unresolved(&face, "Some Card");
        assert!(l[0].parsed.is_err(), "{:?}", l[0].parsed.as_ref().ok());
    }

    #[test]
    fn it_isnt_your_main_phase_is_not_in_that_phase() {
        let a = read(
            "Instant",
            "Draw a card. Then if it isn't your main phase, draw a card.\nDraw a card. If it's not your upkeep, draw a card.",
        );
        let s = format!("{a:?}");
        assert!(s.contains("Not(InStep(Main(Yours)))"), "{s}");
        assert!(s.contains("Not(InStep(Upkeep(Yours)))"), "{s}");
        // Near miss: "it's not your turn" is a turn, not a step. It must
        // parse, or a missing `InStep` proves nothing.
        let a = read(
            "Instant",
            "Draw a card. If it's not your turn, draw a card.",
        );
        let s = format!("{a:?}");
        assert!(s.contains("NotYourTurn"), "{s}");
        assert!(!s.contains("InStep"), "{s}");
    }

    #[test]
    fn end_of_combat_on_your_turn_is_your_end_of_combat_step() {
        let a = read(
            "Enchantment",
            "At end of combat on your turn, draw a card.\nAt the end of combat on your turn, draw a card.",
        );
        let s = format!("{a:?}");
        assert_eq!(s.matches("At(EndOfCombat(Yours))").count(), 2, "{s}");
        // Near miss: "the end of combat" is read only with "on your turn".
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "At the end of combat, draw a card.",
        };
        let l = read_face_unresolved(&face, "Some Card");
        assert!(l[0].parsed.is_err(), "{:?}", l[0].parsed.as_ref().ok());
    }

    #[test]
    fn what_an_other_is_other_than_is_never_the_card() {
        let tree = |type_line: &str, text: &str| {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")[0].parsed.as_ref().ok()
            )
        };
        // Moment of Glory: other than the target, not "this spell".
        let s = tree(
            "Sorcery",
            "Put a +1/+1 counter on target creature you control. If this spell was cast from a graveyard, also put a +1/+1 counter on each other creature you control.",
        );
        assert!(s.contains("OtherThan(Objects { quant: Bound(0)"), "{s}");
        // Near miss: a reference that is no "other" still takes the spell
        // its condition said last.
        let s = tree(
            "Sorcery",
            "Put a +1/+1 counter on target creature you control. If this spell was cast from a graveyard, exile it.",
        );
        assert!(s.contains("Exile(Objects { quant: SelfRef"), "{s}");
    }

    #[test]
    fn becoming_unprepared_removes_the_designation_and_only_after_becomes() {
        let a = read(
            "Enchantment — Aura",
            "Enchant creature\nWhen this Aura enters, tap enchanted creature. It becomes unprepared.",
        );
        let Ability::Triggered { effect, .. } = &a[1] else {
            panic!("{a:?}")
        };
        assert!(
            matches!(&effect[1], Effect::BecomesUnprepared(_)),
            "{effect:?}"
        );
        // Near miss: "unprepared" after "is" is a state the grammar does not
        // read, not the designation being removed.
        let face = Face {
            name: "Some Card",
            type_line: "Instant",
            text: "Target creature is unprepared.",
        };
        let l = read_face_unresolved(&face, "Some Card");
        assert!(l[0].parsed.is_err(), "{:?}", l[0].parsed.as_ref().ok());
    }

    #[test]
    fn you_cant_sacrifice_is_a_rule_of_the_player() {
        let a = read(
            "Legendary Creature — Ferengi Citizen",
            "You can't sacrifice Treasure tokens.",
        );
        let s = format!("{a:?}");
        assert!(
            s.contains("PlayerRestrict { who: You, rules: [CantSacrifice(Objects"),
            "{s}"
        );
        // Near miss: "can't sacrifice" with nothing to sacrifice says nothing.
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "Players can't sacrifice.",
        };
        let l = read_face_unresolved(&face, "Some Card");
        let s = format!("{:?}", l[0].parsed.as_ref().ok());
        assert!(!s.contains("CantSacrifice"), "{s}");
    }

    #[test]
    fn hasnt_dealt_damage_yet_is_no_such_damage_this_game() {
        let a = read(
            "Creature — Beast",
            "This creature has hexproof as long as it hasn't dealt damage yet.\nThis creature has trample as long as it hasn't dealt combat damage yet.",
        );
        let s = format!("{a:?}");
        assert!(s.contains("Not(DidThisGame(DealsDamage(Objects"), "{s}");
        assert!(
            s.contains("Not(DidThisGame(DealsCombatDamage(Objects"),
            "{s}"
        );
        // Near miss: being dealt damage is not dealing it.
        let face = Face {
            name: "Some Card",
            type_line: "Creature — Beast",
            text: "This creature has hexproof as long as it hasn't been dealt damage yet.",
        };
        let l = read_face_unresolved(&face, "Some Card");
        let s = format!("{:?}", l[0].parsed.as_ref().ok());
        assert!(!s.contains("DidThisGame(DealsDamage"), "{s}");
    }

    #[test]
    fn a_prepared_creature_and_the_void_condition() {
        let a = read(
            "Creature — Human Wizard",
            "At the beginning of your upkeep, if this creature isn't prepared, it becomes prepared.\nVoid — At the beginning of your end step, if a nonland permanent left the battlefield this turn or a spell was warped this turn, draw a card.",
        );
        let Ability::Triggered {
            trigger: Trigger::InterveningIf(_, c),
            effect,
            ..
        } = &a[0]
        else {
            panic!("{a:?}")
        };
        assert!(matches!(&**c, Condition::Not(_)));
        assert!(matches!(&effect[0], Effect::BecomesPrepared(_)));
        let s = format!("{:?}", a[1]);
        assert!(s.contains("Or([DidThisTurn(Leaves"), "{s}");
        assert!(s.contains("CastUsing { what"), "{s}");
    }

    #[test]
    fn mana_spent_at_least_and_cast_using_teamwork() {
        let a = read(
            "Instant",
            "Draw a card. If this spell was cast using teamwork, draw two cards instead.",
        );
        assert!(format!("{a:?}").contains("CastUsing { what: Objects { quant: SelfRef"));
        let b = read(
            "Creature — Human",
            "Whenever you cast a noncreature spell, if at least four mana was spent to cast it, draw a card.",
        );
        assert!(format!("{b:?}").contains("AmountIs { n: ManaSpentToCast("));
    }
}

#[cfg(test)]
mod round_nine_c {
    use super::*;
    use ast::*;

    fn read(type_line: &str, text: &str) -> Vec<Ability> {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face_unresolved(&face, "Some Card")
            .into_iter()
            .map(|l| match l.parsed {
                Ok(a) => a,
                Err(b) => panic!("{}: broke at {:?} after {:?}", l.text, b.at, b.read),
            })
            .collect()
    }

    fn event(a: &Ability) -> &Event {
        match a {
            Ability::Triggered {
                trigger: Trigger::When(e),
                ..
            } => e,
            a => panic!("{a:?}"),
        }
    }

    #[test]
    fn attacking_alone_and_while_saddled_are_said_of_the_attacker() {
        let a = read(
            "Creature — Horse Mount",
            "Whenever a creature you control attacks alone, draw a card.\nWhenever this creature attacks while saddled, draw a card.",
        );
        assert!(matches!(event(&a[0]), Event::AttacksAlone { .. }));
        let Event::While { event: e, cond } = event(&a[1]) else {
            panic!("{a:?}")
        };
        let Event::Attacks(x) = &**e else {
            panic!("{e:?}")
        };
        assert!(
            matches!(&**cond, Condition::Is { what, filter } if what == x
            && filter.alts == [vec![Adj::State(State::Saddled)]])
        );
    }

    #[test]
    fn scry_or_surveil_is_two_actions_of_one_player() {
        let a = read(
            "Creature — Human",
            "Whenever you scry or surveil, draw a card.",
        );
        assert_eq!(
            *event(&a[0]),
            Event::Or(vec![
                Event::Performs {
                    who: Player::You,
                    action: "scry".into()
                },
                Event::Performs {
                    who: Player::You,
                    action: "surveil".into()
                },
            ])
        );
    }

    #[test]
    fn youve_cast_and_entered_this_turn_are_past_events_of_the_turn() {
        let a = read(
            "Land",
            "{T}: Add {B} or {R}. Activate only if this land entered this turn or if you control a basic land.",
        );
        assert!(format!("{a:?}")
            .contains("OnlyIf(Or([DidThisTurn(Enters { what: Objects { quant: SelfRef"));
        let b = read(
            "Sorcery",
            "This spell costs {2} less to cast if you've cast another spell this turn.",
        );
        assert!(format!("{b:?}")
            .contains("DidThisTurn(Casts { who: You, what: Objects { quant: Another"));
    }
}

#[cfg(test)]
mod round_nine_d {
    use super::*;
    use ast::*;

    fn read(type_line: &str, text: &str) -> Vec<Ability> {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face_unresolved(&face, "Some Card")
            .into_iter()
            .map(|l| match l.parsed {
                Ok(a) => a,
                Err(b) => panic!("{}: broke at {:?} after {:?}", l.text, b.at, b.read),
            })
            .collect()
    }

    #[test]
    fn behold_is_a_cost_and_beheld_a_condition_on_it() {
        let a = read(
            "Instant",
            "As an additional cost to cast this spell, behold a Goblin or pay {2}.\nDraw a card. If a Goblin was beheld, draw two cards instead.",
        );
        assert!(matches!(&a[0], Ability::Static(s) if matches!(&s[0],
            Static::AdditionalCost(c) if matches!(&c[..], [Cost::OneOf(v)] if matches!(&v[0], Cost::ActionOn { name, .. } if name == "behold")))));
        assert!(format!("{:?}", a[1]).contains("Beheld("));
    }

    #[test]
    fn a_mana_value_said_in_the_past_is_the_one_it_had() {
        let a = read(
            "Instant",
            "Destroy target artifact. If its mana value was 2 or less, draw a card.",
        );
        assert!(format!("{a:?}").contains("cond: Past(AmountIs { n: ManaValueOf("));
    }

    #[test]
    fn its_counters_are_every_counter_on_it_and_a_counter_is_of_any_kind() {
        let a = read(
            "Creature — Insect",
            "When this creature dies, put its counters on target creature you control.\n{1}{U}, Remove a counter from this creature: Draw a card.",
        );
        let s = format!("{a:?}");
        assert!(s.contains("PutThoseCounters { those: Objects { quant: All, filter: Filter { alts: [], kind: Some(Counter(None))"), "{s}");
        assert!(s.contains("RemoveAnyCounters { n: N(1)"), "{s}");
    }

    #[test]
    fn it_said_before_a_trailing_for_each_is_not_what_the_loop_counts() {
        let a = read(
            "Enchantment",
            "Whenever a creature you control attacks, it gets +1/+0 until end of turn for each other attacking creature that shares a creature type with it.",
        );
        let s = format!("{a:?}");
        assert!(
            s.contains("then: [Modify { what: Objects { quant: Unresolved(Triggering)"),
            "{s}"
        );
        let a = read(
            "Instant",
            "Create a 1/1 white Ally creature token. Put a +1/+1 counter on it for each creature your opponents control.",
        );
        // The count is the counters' amount ([for-each-is-the-amount]): no
        // loop, and "it" is still the token, never a counted creature.
        let s = format!("{a:?}");
        assert!(
            s.contains("PutCounters { n: CountOf(") && !s.contains("ForEach"),
            "{s}"
        );
        let b = read_bound(
            "Instant",
            "Create a 1/1 white Ally creature token. Put a +1/+1 counter on it for each creature your opponents control.",
        );
        assert!(
            b.contains("on: Objects { quant: Bound(0) /* made */"),
            "{b}"
        );
        // Said first, "it" is the object of each pass.
        let a = read(
            "Sorcery",
            "For each creature you control, put a +1/+1 counter on it.",
        );
        let s = format!("{a:?}");
        assert!(
            s.contains("on: Objects { quant: Unresolved(Antecedent)"),
            "{s}"
        );
    }

    /// Every bare "it" here is the card; none is `Antecedent`.
    #[test]
    fn it_after_the_card_is_named_anywhere_before_is_the_card() {
        for (type_line, text) in [
            ("Artifact", "At the beginning of your draw step, if this artifact is tapped, it deals 1 damage to you."),
            ("Artifact Creature — Construct", "Remove a +1/+1 counter from this creature: It deals 1 damage to any target."),
            ("Land", "Channel — {2}{W}, Discard this card: It deals 4 damage to target attacking or blocking creature."),
            ("Land — Swamp Forest", "As this land enters, you may pay 2 life. If you don't, it enters tapped."),
            ("Artifact", "If this artifact would enter, you may discard a land card instead. If you do, put this artifact onto the battlefield. If you don't, put it into its owner's graveyard."),
            ("Artifact Creature — Turtle", "Whenever this creature or another artifact you control enters, put a +1/+1 counter on this creature. It can't be blocked this turn."),
            ("Creature — Mouse", "Valiant — Whenever this creature becomes the target of a spell or ability you control for the first time each turn, put a +1/+1 counter on it."),
            ("Creature — Elf", "This creature enters with a +1/+1 counter on it for each color of mana spent to cast it."),
            ("Creature — Spirit", "As long as this creature has three or more +1/+1 counters on it, it can attack as though it didn't have defender."),
        ] {
            let s = format!("{:?}", read(type_line, text));
            assert!(!s.contains("Antecedent"), "{text}\n{s}");
        }
        // The tokens created are what "them" is, not the card.
        let s = format!(
            "{:?}",
            read(
                "Enchantment — Aura",
                "Enchanted creature has \"{T}: Create X 1/1 red Elemental creature tokens with haste, where X is this creature's power. Exile them at the beginning of the next end step.\""
            )
        );
        assert!(
            s.contains("Exile(Objects { quant: Unresolved(Created)"),
            "{s}"
        );
        // "that spell" is the spell that targets, not the creature.
        let s = format!(
            "{:?}",
            read(
                "Creature — Spirit",
                "Whenever this creature becomes the target of a spell, counter that spell."
            )
        );
        assert!(
            !s.contains("Counter { what: Objects { quant: SelfRef"),
            "{s}"
        );
    }

    /// "other" said against an object the ability names, not the card.
    #[test]
    fn other_is_other_than_the_object_it_is_said_against() {
        for (type_line, text, want) in [
            ("Sorcery", "Target creature you control deals damage equal to its power to each other creature and each opponent.", "OtherThan(Objects { quant: Unresolved(Antecedent)"),
            ("Artifact", "Each creature gets +1/+1 for each other creature on the battlefield that shares at least one creature type with it.", "OtherThan(Objects { quant: Itself"),
            ("Enchantment", "Whenever a nontoken creature you control enters, if it doesn't have the same name as another creature you control or a creature card in your graveyard, draw a card.", "quant: One, filter: Filter { alts: [[OtherThan(Objects { quant: Unresolved(Triggering)"),
            ("Legendary Creature — Elf", "Whenever another creature enters, its controller may draw a card if its power is greater than each other creature's power.", "OtherThan(Objects { quant: Unresolved(Triggering)"),
            ("Sorcery", "Each player chooses any number of creatures they control with total power 4 or less, then sacrifices all other creatures they control.", "OtherThan(Objects { quant: Unresolved(Antecedent)"),
            ("Sorcery", "Each player sacrifices a creature or planeswalker of their choice. If you sacrificed a permanent this way, you may return another permanent card from your graveyard to your hand.", "OtherThan(Objects { quant: Unresolved(Antecedent)"),
        ] {
            let s = format!("{:?}", read(type_line, text));
            assert!(s.contains(want) && !s.contains("State(Other)"), "{text}\n{s}");
        }
        // The card's own damage, and another spell: the card.
        let s = format!(
            "{:?}",
            read(
                "Sorcery",
                "Some Card deals 2 damage to each other creature."
            )
        );
        assert!(s.contains("State(Other)"), "{s}");
        let s = format!(
            "{:?}",
            read(
                "Instant",
                "Destroy target creature. If you've cast another spell this turn, draw a card."
            )
        );
        assert!(s.contains("quant: Another"), "{s}");
    }

    /// Urza's Sylex: in a permanent's ability, "all other" after a choice of
    /// objects is other than the chosen, so they survive.
    #[test]
    fn all_other_after_a_permanents_choice_spares_the_chosen() {
        let s = format!(
            "{:?}",
            read(
                "Legendary Artifact",
                "{2}{W}{W}, {T}: Each player chooses six lands they control. Destroy all other permanents."
            )
        );
        assert!(
            s.contains("OtherThan(Objects { quant: Unresolved(Antecedent)")
                && !s.contains("State(Other)"),
            "{s}"
        );
        // Near miss: a color is no object, so "other" is still other than
        // the artifact.
        let s = format!(
            "{:?}",
            read(
                "Artifact",
                "{2}{W}{W}, {T}: Choose a color. Destroy all other permanents."
            )
        );
        assert!(
            s.contains("State(Other)") && !s.contains("OtherThan"),
            "{s}"
        );
    }

    #[test]
    fn the_payer_of_an_unless_decides_before_the_player_who_may() {
        let s = format!(
            "{:?}",
            read(
                "Enchantment",
                "Whenever an opponent casts a spell, you may draw a card unless that player pays {1}."
            )
        );
        assert!(
            s.contains("effect: [Unless { effect: May { who: You"),
            "{s}"
        );
    }

    #[test]
    fn a_sentence_about_a_branchs_choice_is_the_branchs() {
        let s = format!(
            "{:?}",
            read(
                "Legendary Enchantment Creature — Nightmare",
                "At the beginning of your end step, you may sacrifice an artifact, creature, enchantment, land, or planeswalker. If you do, each opponent may sacrifice a permanent of their choice that shares a card type with it. For each opponent who doesn't, that player loses 2 life and you draw a card."
            )
        );
        assert!(
            s.contains("IfYouDo([May { who: EachOpponent") && s.ends_with("}] }])], limits: [] }]"),
            "{s}"
        );
        let s = format!(
            "{:?}",
            read(
                "Enchantment",
                "At the beginning of your draw step, you may draw two additional cards. If you do, choose two cards in your hand drawn this turn. For each of those cards, pay 4 life or put the card on top of your library."
            )
        );
        assert!(s.contains("})), ForEach {"), "{s}");
    }

    #[test]
    fn a_choice_said_with_a_delayed_step_is_made_as_the_delayed_trigger_resolves() {
        let s = format!(
            "{:?}",
            read(
                "Instant",
                "Counter target spell. Its controller may draw up to two cards at the beginning of the next turn's upkeep."
            )
        );
        assert!(
            s.contains("Delayed { step: Upkeep(NextTurns), then: [May {"),
            "{s}"
        );
    }

    #[test]
    fn x_defined_once_binds_every_later_sentence_that_says_it() {
        let a = read(
            "Creature — Merfolk Wizard",
            "When this creature enters, look at the top X cards of your library, where X is your devotion to blue. Put up to one of them on top of your library and the rest on the bottom of your library in a random order. If X is greater than or equal to the number of cards in your library, you win the game.",
        );
        let Ability::Triggered { effect, .. } = &a[0] else {
            panic!("{a:?}")
        };
        assert!(
            matches!(&effect[..], [Effect::Where { then, .. }] if matches!(then.last(), Some(Effect::If { .. }))),
            "{effect:?}"
        );
    }

    #[test]
    fn the_top_card_of_each_players_library_is_one_per_library() {
        let s = format!(
            "{:?}",
            read("Sorcery", "Exile the top card of each player's library.")
        );
        assert!(s.contains("quant: NFromEach(N(1))"), "{s}");
    }

    #[test]
    fn the_bottom_card_of_each_opponents_library_is_one_per_library() {
        let s = format!(
            "{:?}",
            read(
                "Sorcery",
                "Exile the bottom card of each opponent's library."
            )
        );
        assert!(s.contains("quant: NFromEach(N(1))"), "{s}");
    }

    #[test]
    fn the_bottom_card_of_one_players_library_is_one_card() {
        let s = format!(
            "{:?}",
            read(
                "Sorcery",
                "Exile the bottom card of target player's library."
            )
        );
        assert!(
            s.contains("BottomOfLibrary") && !s.contains("NFromEach"),
            "{s}"
        );
    }

    #[test]
    fn if_you_cant_follows_the_instruction_that_could_not_be_done() {
        let s = format!(
            "{:?}",
            read(
                "Artifact",
                "At the beginning of your upkeep, sacrifice a creature. If you can't, sacrifice this artifact."
            )
        );
        assert!(s.contains("If { order: Leading, cond: Cant(You)"), "{s}");
    }

    #[test]
    fn if_you_cant_with_a_verb_after_it_is_no_failed_instruction() {
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "At the beginning of your upkeep, if you can't cast spells, draw a card.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("Cant("), "{s}");
    }

    #[test]
    fn the_exiled_card_is_this_card_when_the_ability_exiled_it() {
        let ability = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature — Assassin",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")[0].parsed.as_ref().ok()
            )
        };
        let s = ability("{2}{U}{B}: Exile this creature, then you may cast the exiled card without paying its mana cost.");
        assert!(
            s.contains(
                "quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [Marked(Exiled)]"
            ),
            "{s}"
        );
        // Another card exiled is that card, never this one.
        let s = ability("{2}{U}{B}: Exile target creature, then you may cast the exiled card without paying its mana cost.");
        assert!(
            s.contains("Bound(0)")
                && !s.contains("SelfRef, filter: Filter { alts: [], kind: None, posts: [Marked"),
            "{s}"
        );
    }

    #[test]
    fn least_power_or_tied_is_no_creature_with_less() {
        let s = format!(
            "{:?}",
            read(
                "Sorcery",
                "Destroy target creature if it has the least power or is tied for least power among creatures on the battlefield."
            )
        );
        assert!(
            s.contains("cond: AmountIs { n: PowerOf(")
                && s.contains("op: Le, value: Least { stat: Power"),
            "{s}"
        );
    }

    #[test]
    fn a_tie_on_another_end_or_stat_is_not_read() {
        for text in [
            "Destroy target creature if it has the greatest power or is tied for least power among creatures on the battlefield.",
            "Destroy target creature if it has the least power or is tied for least toughness among creatures on the battlefield.",
        ] {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            let s = format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            );
            assert!(!s.contains("Least {") && !s.contains("Greatest {"), "{s}");
        }
    }

    #[test]
    fn entering_from_a_zone_is_the_move_from_it() {
        let s = format!(
            "{:?}",
            read(
                "Creature — Phyrexian Dragon",
                "When this creature enters from your graveyard, you may discard your hand. If you do, draw three cards."
            )
        );
        assert!(
            s.contains("PutInto {") && s.contains("to: Battlefield, from: Graveyard(You) }"),
            "{s}"
        );
    }

    #[test]
    fn entering_from_something_not_a_zone_is_no_move_from_it() {
        let face = Face {
            name: "Some Card",
            type_line: "Creature — Elf",
            text: "When this creature enters from a pile, draw a card.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("PutInto"), "{s}");
    }

    #[test]
    fn a_creature_with_another_aura_attached_to_it() {
        let s = format!(
            "{:?}",
            read(
                "Enchantment — Aura",
                "Enchant creature with another Aura attached to it"
            )
        );
        assert!(
            s.contains("posts: [WithAttached(Objects { quant: Another"),
            "{s}"
        );
    }

    #[test]
    fn with_an_object_attached_to_something_else_is_not_attached_to_it() {
        let face = Face {
            name: "Some Card",
            type_line: "Instant",
            text: "Destroy target creature with an Aura attached to target land.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("WithAttached"), "{s}");
    }

    #[test]
    fn losing_all_abilities_and_becoming_a_sized_creature() {
        let s = format!(
            "{:?}",
            read(
                "Instant",
                "Until end of turn, target creature loses all abilities and becomes a blue Frog with base power and toughness 1/1."
            )
        );
        assert!(
            s.contains("Loses {") && s.contains("types: [Color(Blue), Subtype(\"frog\")]"),
            "{s}"
        );
    }

    #[test]
    fn losing_all_abilities_and_becoming_an_unsized_type_is_not_read() {
        let face = Face {
            name: "Some Card",
            type_line: "Instant",
            text: "Target creature loses all abilities and becomes a Frog until end of turn.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("Becomes {"), "{s}");
    }

    #[test]
    fn if_the_player_cant_is_the_player_named_before() {
        let s = format!(
            "{:?}",
            read(
                "Creature — Demon",
                "At the beginning of each player's upkeep, that player sacrifices a creature of their choice. If the player can't, sacrifice this creature."
            )
        );
        assert!(s.contains("cond: Cant(That)"), "{s}");
    }

    #[test]
    fn if_the_player_cant_with_a_verb_after_it_is_no_failed_instruction() {
        let face = Face {
            name: "Some Card",
            type_line: "Creature — Demon",
            text: "At the beginning of each player's upkeep, that player sacrifices a creature of their choice. If the player can't cast spells, sacrifice this creature.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("Cant("), "{s}");
    }

    #[test]
    fn the_top_or_bottom_card_of_each_graveyard_is_one_from_each() {
        for text in [
            "At the beginning of your upkeep, exile the top card of each opponent's graveyard.",
            "At the beginning of your upkeep, exile the bottom card of each player's graveyard.",
        ] {
            let s = format!("{:?}", read("Enchantment", text));
            assert!(s.contains("quant: NFromEach(N(1))"), "{s}");
        }
    }

    /// [n-from-each]: what each player sacrifices or chooses in their own
    /// action is one object per player, not one for them all.
    #[test]
    fn each_players_sacrifice_or_choice_binds_one_from_each() {
        for (type_line, text) in [
            (
                "Sorcery",
                "Each player sacrifices a nontoken creature of their choice. Roll a d20 and add the toughness of the creature you sacrificed this way.",
            ),
            (
                "Sorcery",
                "Each player chooses a creature or planeswalker they control, then sacrifices the rest.",
            ),
        ] {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            let s = format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            );
            assert!(s.contains("quant: NFromEach(N(1))"), "{s}");
        }
    }

    /// Lady Octopus: "your first or second card each turn" is either draw
    /// ([draws-nth-or]).
    #[test]
    fn a_first_or_second_draw_is_either_draw() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree("Whenever you draw your first or second card each turn, put a +1/+1 counter on this creature.");
        assert!(
            s.contains("Or([DrawsNth { who: You, n: 1 }, DrawsNth { who: You, n: 2 }])"),
            "{s}"
        );
        // Near miss: "or" before no count is not a second draw.
        let s = tree("Whenever you draw your second or more card each turn, put a +1/+1 counter on this creature.");
        assert!(!s.contains("DrawsNth"), "{s}");
    }

    /// Power Sink: "lose all unspent mana" empties the player's mana pool
    /// (CR 106.4) ([loses-unspent-mana]).
    #[test]
    fn a_player_loses_all_unspent_mana() {
        let s = format!(
            "{:?}",
            read(
                "Instant",
                "Tap all lands target player controls and that player loses all unspent mana."
            )
        );
        assert!(s.contains("LosesUnspentMana(That)"), "{s}");
        // Near miss: "all mana" without "unspent" is no such effect.
        let face = Face {
            name: "Some Card",
            type_line: "Instant",
            text: "Target player loses all mana.",
        };
        let s = format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("LosesUnspentMana"), "{s}");
    }

    fn bound_tree(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    /// Boundless Realms: a binder X chooses by is bound inside the `Where`
    /// that defines X ([where-x-binds]).
    #[test]
    fn a_binder_counted_by_x_is_bound_inside_its_where() {
        let s = bound_tree(
            "Sorcery",
            "Search your library for up to X basic land cards, where X is the number of lands you control, put them onto the battlefield tapped, then shuffle.",
        );
        assert!(
            s.contains("Spell([Where { then: [With { bind: [Objects { quant: UpTo(X)"),
            "{s}"
        );
        // Near miss: a binder X itself names is bound before X is worked
        // out, so it stays around the `Where`.
        let s = bound_tree(
            "Sorcery",
            "Reveal the top card of your library. Look at the top X cards of your library, where X is the revealed card's mana value. Put one of them into your hand and the rest on the bottom of your library in a random order.",
        );
        assert!(s.contains("Spell([With {"), "{s}");
        assert!(!s.contains("Spell([Where"), "{s}");
    }

    /// Eldritch Evolution: what the definition of X names is no nearer than
    /// what its sentence found ([where-x-not-nearer]).
    #[test]
    fn a_reference_in_the_definition_of_x_is_not_the_nearest() {
        let s = bound_tree(
            "Sorcery",
            "As an additional cost to cast this spell, sacrifice a creature.\nSearch your library for a creature card with mana value X or less, where X is 2 plus the sacrificed creature's mana value. Put that card onto the battlefield, then shuffle.",
        );
        assert!(s.contains("Move { what: Objects { quant: Bound(0)"), "{s}");
        // Near miss: the same creature said again outside the definition
        // is nearer than the found card.
        let s = bound_tree(
            "Sorcery",
            "As an additional cost to cast this spell, sacrifice a creature.\nSearch your library for a creature card with mana value X or less, where X is 2 plus the sacrificed creature's mana value. Return the sacrificed creature to its owner's hand. Put that card onto the battlefield, then shuffle.",
        );
        assert!(
            !s.contains("Move { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Card)"),
            "{s}"
        );
    }

    /// Emergent Woodwurm, Sunbird's Invocation: what X chooses by, and what
    /// is said inside its words, is not what the definition of X names
    /// ([x-not-what-it-counts]).
    #[test]
    fn the_definition_of_x_never_names_what_x_chooses() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, look at the top X cards of your library, where X is its power. You may put a permanent card with mana value X or less from among them onto the battlefield. Put the rest on the bottom of your library in a random order.",
        );
        assert!(s.contains("x: PowerOf(Objects { quant: SelfRef"), "{s}");
        let s = bound_tree(
            "Enchantment",
            "Whenever you cast a spell from your hand, reveal the top X cards of your library, where X is that spell's mana value. You may cast a spell with mana value X or less from among cards revealed this way without paying its mana cost. Put the rest on the bottom of your library in a random order.",
        );
        assert!(s.starts_with("[Some(Let { bind: [Objects { quant: One, filter: Filter { alts: [], kind: Some(Spell), posts: [CastFrom"), "{s}");
        assert!(
            s.contains("x: ManaValueOf(Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: a target its sentence chooses with no X in its words
        // is what "its" names.
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, put X +1/+1 counters on target creature, where X is its power.",
        );
        assert!(s.contains("x: PowerOf(Objects { quant: Bound(0)"), "{s}");
    }

    const BIRTHING: &str = "At the beginning of your end step, if you control a creature, look at the top seven cards of your library. Then you may sacrifice a creature. If you do, you may put a creature card with mana value X or less from among those cards onto the battlefield, where X is 1 plus the sacrificed creature's mana value. Put the rest on the bottom of your library in a random order.";

    /// Birthing Ritual: "from among those cards" after "sacrifice a
    /// creature" is the look's pile, not the one creature ([pool-not-one]).
    #[test]
    fn a_pool_is_never_one_object_chosen_by_a() {
        let s = bound_tree("Enchantment", BIRTHING);
        assert!(
            s.contains("effect: [With { bind: [Objects { quant: Made"),
            "{s}"
        );
        assert!(s.contains("FromAmong(Objects { quant: Bound(1)"), "{s}");
        // Near miss: a set exiled after the look is several objects, and
        // nearer, so "from among them" is the exiled creatures.
        let s = bound_tree(
            "Sorcery",
            "Look at the top seven cards of your library. Then exile all creatures you control. You may put a creature card from among them onto the battlefield.",
        );
        assert!(s.contains("With { bind: [Objects { quant: All"), "{s}");
        assert!(!s.contains("quant: Made"), "{s}");
    }

    /// Venom, Lethal Protector: a definition in a closing "may" clause
    /// covers the clause before it that says X ([where-x-binds]).
    #[test]
    fn a_where_in_a_closing_may_covers_the_clauses_before_it() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, you may sacrifice another creature. If you do, draw X cards, then you may put a permanent card with mana value X or less from your hand onto the battlefield, where X is the sacrificed creature's mana value.",
        );
        assert!(s.contains("IfYouDo([Where { then: [Draw"), "{s}");
        // Near miss: a clause before that says no X stays outside.
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, you may sacrifice another creature. If you do, draw a card, then you may put a permanent card with mana value X or less from your hand onto the battlefield, where X is the sacrificed creature's mana value.",
        );
        assert!(s.contains("IfYouDo([Draw"), "{s}");
        assert!(s.contains("May { who: You, then: [Where {"), "{s}");
    }

    /// Mudslide, Rogue Skycaptain: "pay {2} for each …" as its own verb is
    /// one payment whose mana is counted ([pay-per]).
    #[test]
    fn a_payment_for_each_is_one_payment() {
        let s = bound_tree(
            "Enchantment",
            "At the beginning of your upkeep, you may pay {2} for each creature you control. If you don't, sacrifice this enchantment.",
        );
        assert!(s.contains("Pay { who: You, cost: [ManaPer {"), "{s}");
        assert!(!s.contains("ForEach"), "{s}");
        // Near miss: a leading "for each" is a choice made once per object.
        let s = bound_tree(
            "Enchantment",
            "At the beginning of your upkeep, for each creature you control, you may pay {2}. If you don't, sacrifice this enchantment.",
        );
        assert!(s.contains("ForEach") && !s.contains("ManaPer"), "{s}");
    }

    /// Moment of Truth: "one into your graveyard" after "put one of those
    /// cards into your hand" picks from the look's pile, not from the one
    /// card picked before ([pool-not-one]).
    #[test]
    fn one_of_those_cards_is_no_pool_either() {
        let s = bound_tree(
            "Instant",
            "Look at the top three cards of your library. Put one of those cards into your hand, one into your graveyard, and one on the bottom of your library.",
        );
        assert!(!s.contains("With { bind: [Objects { quant: N(N(1))"), "{s}");
        assert_eq!(
            s.matches("FromAmong(Objects { quant: Bound(0)").count(),
            3,
            "{s}"
        );
        // Near miss: two cards are a set to choose from among.
        let s = bound_tree(
            "Sorcery",
            "Look at the top five cards of your library. Exile two of those cards. Put one of them into your hand.",
        );
        assert!(s.contains("With { bind: [Objects { quant: N(N(2))"), "{s}");
    }

    /// Wake to Slaughter: "it" right after "Return the other to the
    /// battlefield" is that other card, the rest of the opponent's pick,
    /// not the picked card ([it-after-the-other]).
    #[test]
    fn it_after_the_other_is_the_other() {
        let s = bound_tree(
            "Sorcery",
            "Choose up to two target creature cards in your graveyard. An opponent chooses one of them. Return that card to your hand. Return the other to the battlefield under your control. It gains haste. Exile it at the beginning of the next end step.",
        );
        assert!(
            s.contains("Modify { what: Objects { quant: Rest { of: 0 }"),
            "{s}"
        );
        assert!(
            s.contains("then: [Exile(Objects { quant: Rest { of: 0 }"),
            "{s}"
        );
        assert!(s.contains("to: Hand(You)"), "{s}");
        // Near miss: "that card" names the pick by its noun, and the pick
        // is what it fits.
        let s = bound_tree(
            "Sorcery",
            "Choose up to two target creature cards in your graveyard. An opponent chooses one of them. Return that card to your hand. Return the other to the battlefield under your control. That card gains haste.",
        );
        assert!(s.contains("Modify { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Card)"), "{s}");
        assert!(!s.contains("Modify { what: Objects { quant: Rest"), "{s}");
    }

    /// Bounty of Skemfar: "up to one Elf card from among them" after "up to
    /// one land card from among them" picks from the revealed cards
    /// ([pool-not-one]).
    #[test]
    fn up_to_one_is_no_pool_either() {
        let s = bound_tree(
            "Sorcery",
            "Reveal the top six cards of your library. You may put up to one land card from among them onto the battlefield tapped and up to one Elf card from among them into your hand. Put the rest on the bottom of your library in a random order.",
        );
        assert!(!s.contains("With { bind: [Objects { quant: UpTo(N(1)), filter: Filter { alts: [[Type(\"land\")]]"), "{s}");
        assert!(s.contains("May { who: You, then: [Move { what: Objects { quant: UpTo(N(1)), filter: Filter { alts: [[Type(\"land\")]], kind: Some(Card), posts: [FromAmong(Objects { quant: Bound(0)"), "{s}");
        assert!(s.contains("[[Subtype(\"elf\")]], kind: Some(Card), posts: [FromAmong(Objects { quant: Bound(0)"), "{s}");
        // Near miss: up to two land cards are a set to choose from among.
        let s = bound_tree(
            "Sorcery",
            "Reveal the top six cards of your library. You may put up to two land cards from among them onto the battlefield tapped and up to one Elf card from among them into your hand. Put the rest on the bottom of your library in a random order.",
        );
        assert!(
            s.contains("With { bind: [Objects { quant: UpTo(N(2))"),
            "{s}"
        );
    }

    /// Bounty of Skemfar: two picks from among one revealed pile, both
    /// under the one "You may", and "the rest" is what both left of the
    /// pile ([the-other], [may-elided-put]).
    #[test]
    fn the_rest_after_two_picks_from_one_pile_is_of_the_pile() {
        let s = bound_tree(
            "Sorcery",
            "Reveal the top six cards of your library. You may put up to one land card from among them onto the battlefield tapped and up to one Elf card from among them into your hand. Put the rest on the bottom of your library in a random order.",
        );
        assert!(s.contains("May { who: You, then: [Move { what: Objects { quant: UpTo(N(1)), filter: Filter { alts: [[Type(\"land\")]]"), "{s}");
        assert!(s.contains("order: None }, Move { what: Objects { quant: UpTo(N(1)), filter: Filter { alts: [[Subtype(\"elf\")]]"), "{s}");
        // One binder in scope, the reveal: the rest is of it.
        assert_eq!(s.matches("With { bind").count(), 1, "{s}");
        assert!(
            s.contains("Move { what: Objects { quant: Rest { of: 0 }"),
            "{s}"
        );
        // Near miss: two picks from the pile, but the second replaces the
        // first ("instead"), so the rest is of whichever was made
        // ([instead-either-object]), not of the pile.
        let s = bound_tree(
            "Sorcery",
            "Look at the top X cards of your library, where X is the number of lands you control. Put one of those cards into your hand. If this spell was kicked, put two of those cards into your hand instead. Put the rest on the bottom of your library in a random order.",
        );
        assert!(
            s.contains("Move { what: Objects { quant: RestOfEither("),
            "{s}"
        );
        // Near miss: "and the rest" with the verb said once is not a pick
        // under the option; it goes either way ([rest-outside-may]).
        let s = bound_tree(
            "Sorcery",
            "Reveal the top six cards of your library. You may put up to one land card from among them onto the battlefield tapped and the rest into your graveyard.",
        );
        assert!(
            s.contains("order: None }] }, Move { what: Objects { quant: Rest { of: 0 }"),
            "{s}"
        );
    }

    /// Recantation: X counts the counters on this object, so the target
    /// count is fixed as the ability goes on the stack ([where-x-binds]).
    #[test]
    fn counters_on_this_object_lift_the_where_over_targets() {
        let s = bound_tree(
            "Enchantment",
            "{U}, Sacrifice this enchantment: Return up to X target permanents to their owners' hands, where X is the number of verse counters on this enchantment.",
        );
        assert!(s.starts_with("[Some(Where { x: CountOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Counter(Some(\"verse\")))"), "{s}");
        // Near miss: counters on another object stay the effect's.
        let s = bound_tree(
            "Enchantment",
            "{U}, Sacrifice this enchantment: Return up to X target permanents to their owners' hands, where X is the number of verse counters on enchanted creature.",
        );
        assert!(s.starts_with("[Some(Activated {"), "{s}");
        assert!(s.contains("effect: [Where { then: [Move"), "{s}");
    }

    /// Foil: "discard an Island card and another card" is two discards
    /// ([discard-and-another]).
    #[test]
    fn discard_a_card_and_another_is_two_discards() {
        let s = bound_tree(
            "Instant",
            "You may discard an Island card and another card rather than pay this spell's mana cost.",
        );
        assert!(s.contains("Let { bind: [Objects { quant: One, filter: Filter { alts: [[Subtype(\"island\")]], kind: Some(Card)"), "{s}");
        assert!(
            s.contains("AlternativeCost([Discard(Objects { quant: Introduced(0)"),
            "{s}"
        );
        assert!(s.contains("Discard(Objects { quant: One, filter: Filter { alts: [[OtherThan(Objects { quant: Bound(0)"), "{s}");
        // Near miss: "and another creature" is no card to discard.
        let s = bound_tree(
            "Instant",
            "You may discard an Island card and another creature rather than pay this spell's mana cost.",
        );
        assert_eq!(s, "[None]");
    }

    /// Battalion: "this creature and at least two other creatures attack"
    /// is this creature and at least two others ([self-and-another]).
    #[test]
    fn battalion_is_self_and_at_least_two_others() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature and at least two other creatures attack, this creature gets +2/+2 until end of turn.",
        );
        assert!(
            s.contains(
                "When(Attacks(Objects { quant: SelfAndAtLeast { me: Objects { quant: SelfRef"
            ),
            "{s}"
        );
        assert!(
            s.contains("}, n: N(2) }, filter: Filter { alts: [[Type(\"creature\")]]"),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "Whenever Some Card and at least one other Warrior attack, draw a card.",
        );
        assert!(
            s.contains("}, n: N(1) }, filter: Filter { alts: [[Subtype(\"warrior\")]]"),
            "{s}"
        );
        let s = bound_tree(
            "Artifact",
            "Whenever equipped creature and at least one other creature attack, draw a card.",
        );
        assert!(
            s.contains(
                "When(Attacks(Objects { quant: SelfAndAtLeast { me: Objects { quant: Equipped"
            ),
            "{s}"
        );
        // "at least two Zombies" with no "other" names this creature apart
        // from the two (Enkira, Hostile Scavenger).
        let s = bound_tree(
            "Creature",
            "Whenever Some Card and at least two Zombies attack, draw a card.",
        );
        assert!(
            s.contains("}, n: N(2) }, filter: Filter { alts: [[Subtype(\"zombie\")]]"),
            "{s}"
        );
        // "this token" (Valor's Reach Tag Team).
        let s = bound_tree(
            "Token Creature",
            "Whenever this token and at least one other creature token attack, put a +1/+1 counter on this token.",
        );
        assert!(
            s.contains(
                "When(Attacks(Objects { quant: SelfAndAtLeast { me: Objects { quant: SelfRef"
            ),
            "{s}"
        );
        assert!(s.contains("kind: Some(Token)"), "{s}");
        // Near miss: "two Zombies" without "at least" says no lower bound,
        // and the arm refuses it.
        let s = bound_tree(
            "Creature",
            "Whenever Some Card and two Zombies attack, draw a card.",
        );
        assert!(!s.contains("SelfAndAtLeast"), "{s}");
        assert_eq!(s, "[None]");
    }

    /// Chroma: mana symbols are counted where a mana cost holds them, and
    /// those of permanents a player controls are that player's devotion
    /// ([mana-symbols-in]).
    #[test]
    fn chroma_counts_mana_symbols_in_mana_costs() {
        let s = bound_tree(
            "Creature",
            "Some Card's power and toughness are each equal to the number of black mana symbols in the mana costs of cards in your graveyard.",
        );
        assert!(s.contains("kind: Some(ManaSymbol), posts: [InManaCostOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Card), posts: [In(Graveyard(You))]"), "{s}");
        assert!(s.contains("alts: [[Color(Black)]]"), "{s}");
        let s = bound_tree(
            "Creature",
            "When this creature enters, it deals damage to target creature equal to the number of red mana symbols in the mana costs of permanents you control.",
        );
        assert!(s.contains("n: CountOf(Objects { quant: Plural, filter: Filter { alts: [[Color(Red)]], kind: Some(ManaSymbol), posts: [InManaCostOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Permanent), posts: [Controller(You)]"), "{s}");
        assert!(!s.contains("Devotion"), "{s}");
        let s = bound_tree(
            "Enchantment",
            "{2}, Sacrifice a creature: This enchantment deals damage to any target equal to the number of red mana symbols in the sacrificed creature's mana cost.",
        );
        assert!(
            s.contains("kind: Some(ManaSymbol), posts: [InManaCostOf("),
            "{s}"
        );
        let s = bound_tree(
            "Sorcery",
            "Reveal any number of cards in your hand. You gain 2 life for each green mana symbol in those cards' mana costs.",
        );
        assert!(s.contains("GainLife { who: You, n: Twice(CountOf(Objects { quant: Plural, filter: Filter { alts: [[Color(Green)]], kind: Some(ManaSymbol), posts: [InManaCostOf(Objects { quant: Bound(0)"), "{s}");
        // Near miss: "mana symbols" said nowhere a mana cost holds them
        // is refused.
        let s = bound_tree(
            "Creature",
            "Some Card's power is equal to the number of red mana symbols you control.",
        );
        assert_eq!(s, "[None]");
    }

    /// Oath of Kaya: what a player attacks with their creatures may be a
    /// planeswalker ([attacks-planeswalker-with]).
    #[test]
    fn a_player_attacks_a_planeswalker_with_creatures() {
        let s = bound_tree(
            "Legendary Enchantment",
            "Whenever an opponent attacks a planeswalker you control with one or more creatures, Some Card deals 2 damage to that player and you gain 2 life.",
        );
        assert!(
            s.contains("AttacksWith { who: AnOpponent, what: Objects { quant: AtLeast(1)")
                || s.contains("AttacksWith { who: AnOpponent"),
            "{s}"
        );
        assert!(s.contains("at: Some(Objects(Objects { quant: One, filter: Filter { alts: [[Type(\"planeswalker\")]]"), "{s}");
        // "one or more planeswalkers" triggers once in all, so it keeps its
        // `AtLeast` rather than becoming the per-planeswalker `One`.
        let s = bound_tree(
            "Legendary Enchantment",
            "Whenever an opponent attacks one or more planeswalkers you control with one or more creatures, Some Card deals 2 damage to that player.",
        );
        assert!(s.contains("at: Some(Objects(Objects { quant: AtLeast(N(1)), filter: Filter { alts: [[Type(\"planeswalker\")]]"), "{s}");
        // Near miss: a creature can't be attacked (CR 508.1b).
        let s = bound_tree(
            "Legendary Enchantment",
            "Whenever an opponent attacks a creature you control with one or more creatures, Some Card deals 2 damage to that player and you gain 2 life.",
        );
        assert_eq!(s, "[None]");
    }

    /// Thriving Isle: a color choice that excludes one, and mana that is a
    /// symbol or one mana of that color ([choice-except]).
    #[test]
    fn a_choice_other_than_a_value_and_mana_of_the_chosen_color() {
        let s = bound_tree(
            "Land",
            "As Some Card enters, choose a color other than blue.",
        );
        assert!(s.contains("Except { of: Color, but: [\"blue\"] }"), "{s}");
        let s = bound_tree("Creature", "{1}{U}: Choose a creature type other than Wall. Target creature becomes that type until end of turn.");
        assert!(
            s.contains("Except { of: CreatureType, but: [\"wall\"] }"),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "As Some Card enters, choose a card type other than creature or land.",
        );
        assert!(s.contains("but: [\"creature\", \"land\"]"), "{s}");
        // Near miss: "wall" names no color.
        let s = bound_tree(
            "Land",
            "As Some Card enters, choose a color other than wall.",
        );
        assert!(!s.contains("Except"), "{s}");
        let s = bound_tree("Land", "{T}: Add {U} or one mana of the chosen color.");
        assert!(
            s.contains(
                "Or([Symbols(Mana([\"U\"])), Of { n: N(1), pick: Stated, within: Some(Chosen) }])"
            ),
            "{s}"
        );
        // Near miss: only one mana by its color follows the symbols.
        let s = bound_tree("Land", "{T}: Add {U} or two mana of the chosen color.");
        assert!(!s.contains("Or("), "{s}");
    }

    /// Ballyrush Banneret: "Kithkin spells and Soldier spells" is one set of
    /// spells of either subtype ([spells-and-spells]).
    #[test]
    fn spells_and_spells_are_one_set() {
        let both = "alts: [[Subtype(\"kithkin\")], [Subtype(\"soldier\")]], kind: Some(Spell)";
        let s = bound_tree(
            "Creature",
            "Kithkin spells and Soldier spells you cast cost {1} less to cast.",
        );
        assert!(s.contains(both), "{s}");
        // Near miss: spells then cards are not one set of spells.
        let s = bound_tree(
            "Creature",
            "Kithkin spells and Soldier cards you cast cost {1} less to cast.",
        );
        assert!(
            !s.contains("[Subtype(\"kithkin\")], [Subtype(\"soldier\")]"),
            "{s}"
        );
    }

    /// Strive, Fireball: the spell's targets less one
    /// ([targets-beyond-the-first]).
    #[test]
    fn strive_costs_more_for_each_target_beyond_the_first() {
        let s = bound_tree(
            "Instant",
            "This spell costs {2}{R} more to cast for each target beyond the first.",
        );
        assert!(
            s.contains("per: Minus(NumberOfTargets(Objects { quant: SelfRef"),
            "{s}"
        );
        // Near miss: "beyond the second" is not the first target's discount.
        let s = bound_tree(
            "Instant",
            "This spell costs {2}{R} more to cast for each target beyond the second.",
        );
        assert_eq!(s, "[None]");
    }

    /// Sakashima, Mirror Gallery: the legend rule never applies to those
    /// permanents ([legend-rule-doesnt-apply]).
    #[test]
    fn the_legend_rule_doesnt_apply() {
        let s = bound_tree(
            "Creature",
            "The \"legend rule\" doesn't apply to permanents you control.",
        );
        assert!(
            s.contains("LegendRuleDoesntApply(Some(Objects { quant: Plural"),
            "{s}"
        );
        let s = bound_tree("Artifact", "The \"legend rule\" doesn't apply.");
        assert!(s.contains("LegendRuleDoesntApply(None)"), "{s}");
        // Near miss: a duration makes it an effect (Hall of Echoes).
        let s = bound_tree(
            "Artifact",
            "The \"legend rule\" doesn't apply to permanents you control this turn.",
        );
        assert_eq!(s, "[None]");
    }

    /// Omnath, Upwelling: a static that keeps unspent mana in the pool
    /// ([keeps-unspent-mana]).
    #[test]
    fn a_static_keeps_unspent_mana() {
        let s = bound_tree(
            "Creature",
            "You don't lose unspent green mana as steps and phases end.",
        );
        assert!(
            s.contains("Static([KeepsMana { who: You, color: Some(Green) }])"),
            "{s}"
        );
        let s = bound_tree(
            "Enchantment",
            "Players don't lose unspent mana as steps and phases end.",
        );
        assert!(s.contains("KeepsMana { who: Each, color: None }"), "{s}");
        // Near miss: only the pool's emptying at each step and phase.
        let s = bound_tree(
            "Creature",
            "You don't lose unspent green mana as combat ends.",
        );
        assert_eq!(s, "[None]");
    }

    /// Destiny Spinner: "It's still a land." after X's definition is what
    /// the becomes keeps ([still-a-land]).
    #[test]
    fn still_a_land_after_where_x() {
        let s = bound_tree(
            "Creature",
            "{3}{G}: Target land you control becomes an X/X Elemental creature with trample and haste until end of turn, where X is the number of enchantments you control. It's still a land.",
        );
        assert!(s.contains("keeps: Listed([Type(\"land\")])"), "{s}");
        assert!(s.contains("Where {"), "{s}");
        // Near miss: a becomes that already said what it keeps takes no
        // second "still".
        let s = bound_tree(
            "Creature",
            "{3}{G}: Target land you control becomes an X/X Elemental creature in addition to its other types until end of turn, where X is the number of enchantments you control. It's still a land.",
        );
        assert_eq!(s, "[None]");
    }

    /// Irresistible Prey: "must be blocked this turn if able" on its own
    /// ([must-be-blocked-this-turn]).
    #[test]
    fn must_be_blocked_this_turn_alone() {
        let s = bound_tree(
            "Sorcery",
            "Target creature must be blocked this turn if able.",
        );
        assert!(s.contains("rule: MustBeBlocked, dur: ThisTurn"), "{s}");
        // Anzrag: "each combat this turn" is the same requirement.
        let s = bound_tree(
            "Creature",
            "{3}{R}{R}{G}{G}: This creature must be blocked each combat this turn if able.",
        );
        assert!(s.contains("rule: MustBeBlocked, dur: ThisTurn"), "{s}");
        // Near miss: a number of blockers is another rule.
        let s = bound_tree(
            "Sorcery",
            "Target creature must be blocked by two creatures this turn if able.",
        );
        assert_eq!(s, "[None]");
    }

    /// Rally Maneuver: "other" after an earlier target that could be one of
    /// these excludes that target, not the source ([other-target]).
    #[test]
    fn other_target_after_an_earlier_target() {
        let s = bound_tree(
            "Instant",
            "Target creature gets +2/+0 and gains first strike until end of turn. Up to one other target creature gets +0/+2 and gains lifelink until end of turn.",
        );
        assert!(
            s.contains("OtherTarget { n: N(1), up_to: true, than: EarlierTargets }"),
            "{s}"
        );
        // Near miss: the earlier target is an Equipment, which no attacking
        // creature is, so "other" is other than the source (Amy Rose).
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, attach up to one target Equipment to it. Then up to one other target attacking creature gets +1/+0 until end of turn.",
        );
        assert!(
            s.contains("OtherTarget { n: N(1), up_to: true, than: Source }"),
            "{s}"
        );
    }

    /// The Brothers' War, Arc Trail: "any other target" after "any target"
    /// is other than that target; Pain for All's is other than the creature
    /// dealing the damage ([any-other-target]).
    #[test]
    fn any_other_target_says_what_it_is_other_than() {
        let s = bound_tree(
            "Sorcery",
            "Some Card deals 2 damage to any target and 1 damage to any other target.",
        );
        assert!(
            s.contains("AnyOtherTarget { n: N(1), up_to: false, than: EarlierTargets }"),
            "{s}"
        );
        let s = bound_tree(
            "Enchantment — Aura",
            "When this Aura enters, enchanted creature deals damage equal to its power to any other target.",
        );
        assert!(
            s.contains("AnyTarget { n: N(1), up_to: false }, filter: Filter { alts: [[OtherThan(Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: the card deals the damage and named no target before,
        // so "other" is other than the source (Screaming Nemesis).
        let s = bound_tree(
            "Creature",
            "Whenever this creature is dealt damage, it deals that much damage to any other target.",
        );
        assert!(
            s.contains("AnyOtherTarget { n: N(1), up_to: false, than: Source }"),
            "{s}"
        );
    }

    /// Tymna: "each of your postcombat main phases" is the step "your
    /// postcombat main phase" begins ([each-of-your-postcombat-main-phases]).
    #[test]
    fn each_of_your_postcombat_main_phases() {
        let s = bound_tree(
            "Creature",
            "At the beginning of each of your postcombat main phases, draw a card.",
        );
        assert!(s.contains("At(PostcombatMain(Yours))"), "{s}");
        // Near miss: another step said the same way is not this arm's.
        let s = bound_tree(
            "Creature",
            "At the beginning of each of your upkeeps, draw a card.",
        );
        assert_eq!(s, "[None]");
    }

    /// Tekuthal, Ezuri: proliferating is a keyword action a trigger or a
    /// replacement watches for ([performs-proliferate]).
    #[test]
    fn proliferate_is_watched() {
        let s = bound_tree(
            "Creature",
            "If you would proliferate, proliferate twice instead.",
        );
        assert!(
            s.contains("Replacement { event: Performs { who: You, action: \"proliferate\" }, instead: [Repeat { times: N(2)"),
            "{s}"
        );
        let s = bound_tree("Creature", "Whenever you proliferate, draw a card.");
        assert!(
            s.contains("When(Performs { who: You, action: \"proliferate\" })"),
            "{s}"
        );
        // Near miss: "would" with another keyword action is not read by
        // this arm.
        let s = bound_tree("Creature", "If you would scry, proliferate instead.");
        assert_eq!(s, "[None]");
    }

    /// Tinybones Joins Up: "any number of target players each mill a card
    /// and lose 1 life" chooses the players once; the life loss is
    /// theirs, said back as `That` ([continued-subject]).
    #[test]
    fn plural_target_players_continued() {
        let s = bound_tree(
            "Sorcery",
            "Any number of target players each mill a card and lose 1 life.",
        );
        assert!(
            s.contains("Mill { who: AnyNumberOfTarget")
                && s.contains("LoseLife { who: That")
                && s.matches("AnyNumberOfTarget").count() == 1,
            "{s}"
        );
        // Near miss: a clause with its own subject after "and" is not
        // continued, so "you" stays you.
        let s = bound_tree(
            "Sorcery",
            "Any number of target players each mill a card and you lose 1 life.",
        );
        assert!(s.contains("LoseLife { who: You"), "{s}");
    }

    /// Scheming Symmetry: "Choose two target players. Each of them
    /// searches …" is two target players each searching, and each finds
    /// their own card ([choose-target-players-each]).
    #[test]
    fn choose_target_players_each_of_them() {
        let s = bound_tree(
            "Sorcery",
            "Choose two target players. Each of them searches their library for a card, then shuffles and puts that card on top.",
        );
        assert!(
            s.contains("bind: [Objects { quant: NFromEach(N(1))")
                && s.contains("Search { who: NTarget { n: 2, up_to: false }"),
            "{s}"
        );
        // "then shuffles and puts that card on top" continues the two
        // players chosen once ([continued-subject]), never a second choice.
        assert!(
            s.contains("Shuffle(That)")
                && s.contains("Performed { by: That")
                && s.matches("NTarget").count() == 1,
            "{s}"
        );
        // Near miss: "choose two target creatures. Each of them …" names
        // no players, so it is no player subject.
        let s = bound_tree(
            "Sorcery",
            "Choose two target creatures. Each of them gets +1/+1 until end of turn.",
        );
        assert!(!s.contains("NTarget"), "{s}");
    }

    /// Burn Together: "Then sacrifice it" is the target creature you
    /// control, never the other target, which may be anyone's
    /// ([sacrifice-yours]).
    #[test]
    fn sacrifice_it_is_yours() {
        let s = bound_tree(
            "Instant",
            "Target creature you control deals damage equal to its power to any other target. Then sacrifice it.",
        );
        assert!(
            s.starts_with("[Some(Let { bind: [Objects { quant: Target { n: N(1), up_to: false }, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(You)], or: None } }], ability")
                && s.contains("Sacrifice { who: You, what: Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: the tokens a creation made are yours unsaid, so "those
        // tokens" stays the copies, not the creature tokens you control.
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, for each creature token you control that entered this turn, create a tapped and attacking token that's a copy of that token. At the beginning of the next end step, sacrifice those tokens.",
        );
        assert!(s.contains("With { bind: [Objects { quant: Made"), "{s}");
    }

    /// The Flood of Mars: "If it's a creature, … If it's a land, it becomes
    /// an Island" asks both questions of the target, never of the card the
    /// first branch's copy named ([parallel-ifs]).
    #[test]
    fn parallel_ifs_test_one_object() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, put a flood counter on another target creature or land. If it's a creature, it becomes a copy of this creature. If it's a land, it becomes an Island in addition to its other types.",
        );
        assert!(
            s.contains("Becomes { what: Objects { quant: Bound(0)")
                && s.matches("cond: Is { what: Objects { quant: Bound(0)").count() == 2
                && !s.contains("quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, filter: Filter { alts: [[Type(\"land\")]]"),
            "{s}"
        );
        // Near miss: with no "If it's …" just before, the "it" of "If it's
        // a land" is not held to an earlier condition's object.
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, put a flood counter on another target creature or land. Then it becomes a copy of this creature. If it's a land, it becomes an Island in addition to its other types.",
        );
        assert!(
            s.contains("cond: Is { what: Objects { quant: SelfRef"),
            "{s}"
        );
    }

    /// Misfortune Teller: "If it was a creature card, … If it was a land
    /// card, …" asks both of the exiled target, never of the Rogue token
    /// the first branch made ([parallel-ifs]).
    #[test]
    fn parallel_ifs_in_the_past_test_one_object() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature enters, exile target card from a graveyard. If it was a creature card, create a 2/2 black Rogue creature token. If it was a land card, create a Treasure token. Otherwise, you gain 3 life.",
        );
        assert!(
            s.matches("cond: Past(Is { what: Objects { quant: Bound(0)")
                .count()
                == 2
                && !s.contains("quant: Made"),
            "{s}"
        );
        // Near miss: with another effect between them, the past "If it
        // was …" keeps the nearest fit, the token.
        let s = bound_tree(
            "Creature",
            "Whenever this creature enters, exile target card from a graveyard. If it was a creature card, create a 2/2 black Rogue creature token. Then you gain 2 life. If it was a land card, create a Treasure token.",
        );
        assert!(s.contains("quant: Made"), "{s}");
    }

    /// Heavy Mattock: a static "it gets an additional +1/+1" is the one
    /// bonus, beside the first ([static-gets-additional]).
    #[test]
    fn static_gets_an_additional_bonus() {
        let s = bound_tree(
            "Artifact — Equipment",
            "As long as equipped creature is a Human, it gets an additional +1/+1.",
        );
        assert!(
            s.contains("then: [Modify { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: Some(Pt { power: N(1), toughness: N(1), signed: true }), has: [], per: None }]"),
            "{s}"
        );
        // Near miss: "an additional" before no bonus is not one, so the
        // static's arm takes none of it.
        let s = bound_tree(
            "Artifact — Equipment",
            "As long as equipped creature is a Human, it gets an additional poison counter.",
        );
        assert!(s.contains("[None]") && !s.contains("Modify"), "{s}");
    }

    /// Overpowering Attack: the point said after the first phase is the
    /// same list "after this phase, there is … followed by …" makes
    /// ([phase-point-after-first]).
    #[test]
    fn phase_point_said_after_the_first_phase() {
        for text in [
            "There is an additional combat phase after this phase, followed by an additional main phase.",
            "There is an additional combat phase after this phase followed by an additional main phase.",
        ] {
            let s = bound_tree("Sorcery", text);
            assert!(s.contains("AdditionalPhases { after: None, phases: [Combat, Main] }"), "{s}");
        }
        // Near miss: "followed by" a phase that isn't an added one is no
        // part of the list.
        let s = bound_tree(
            "Sorcery",
            "There is an additional combat phase after this phase, followed by your end step.",
        );
        assert!(s.contains("[None]"), "{s}");
    }

    /// All-Out Assault: "When you next attack this turn, …" is a delayed
    /// trigger on your next declaration of attackers ([next-attack]).
    #[test]
    fn when_you_next_attack() {
        let s = bound_tree(
            "Sorcery",
            "When you next attack this turn, untap each creature you control.",
        );
        assert!(
            s.contains("DelayedNext { event: YouAttack, dur: ThisTurn"),
            "{s}"
        );
        // Near miss: attacking with something is another event, which the
        // arm refuses.
        let s = bound_tree(
            "Sorcery",
            "When you next attack with a creature this turn, untap each creature you control.",
        );
        assert!(!s.contains("YouAttack"), "{s}");
    }

    /// Malignus, Questing Beast: "damage that would be dealt by X can't be
    /// prevented" is the static rule for that source's damage only
    /// ([damage-cant-be-prevented]).
    #[test]
    fn damage_by_a_source_cant_be_prevented() {
        let s = bound_tree(
            "Creature",
            "Combat damage that would be dealt by creatures you control can't be prevented.",
        );
        assert!(s.contains("DamageCantBePrevented { combat: true, by: Some(Objects { quant: Plural, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(You)]"), "{s}");
        // Near miss: damage dealt *to* something is another rule, which
        // the arm refuses rather than reading as every source's.
        let s = bound_tree(
            "Creature",
            "Damage that would be dealt to this creature can't be prevented.",
        );
        assert!(!s.contains("DamageCantBePrevented"), "{s}");
    }

    /// Hundred-Battle Veteran: "If you do" after a permission to cast this
    /// card is the rule for that cast ([if-you-do-cast-this-way]).
    #[test]
    fn if_you_do_after_a_cast_permission() {
        let s = bound_tree(
            "Creature",
            "You may cast this card from your graveyard. If you do, it enters with a finality counter on it.",
        );
        assert!(s.contains("PermissionRules { permissions: [PlayFrom { verb: Cast, what: Objects { quant: SelfRef"), "{s}");
        assert!(
            s.contains("rules: [EntersWithCounters { what: Objects { quant: SelfRef"),
            "{s}"
        );
        // Near miss: after a permission for other spells, "If you do" names
        // no one cast, so the line is refused.
        let s = bound_tree(
            "Creature",
            "You may cast creature spells from your graveyard. If you do, it enters with a finality counter on it.",
        );
        assert!(!s.contains("PermissionRules"), "{s}");
    }

    /// Kotis, the Fangkeeper: "the amount of damage dealt" said bare is the
    /// trigger's damage, as "the damage dealt" is ([that-damage-amount-of]).
    #[test]
    fn the_amount_of_damage_dealt_is_the_triggers() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, you gain life equal to the amount of damage dealt.",
        );
        assert!(s.contains("ThatDamage"), "{s}");
        // Near miss: dealt to someone named is not the trigger's damage.
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, you gain life equal to the amount of damage dealt to that player this turn.",
        );
        assert!(!s.contains("ThatDamage"), "{s}");
    }

    /// Tam, Mindful First-Year: "hexproof from each of its colors" is from
    /// each creature's own colors ([from-its-colors]).
    #[test]
    fn hexproof_from_each_of_its_colors() {
        let s = bound_tree(
            "Creature",
            "Each other creature you control has hexproof from each of its colors.",
        );
        assert!(
            s.contains("param: Some(Color(ColorsOf(Objects { quant: Itself"),
            "{s}"
        );
        // Near miss: another palette after "each" is not its own colors.
        let s = bound_tree(
            "Creature",
            "Each other creature you control has hexproof from each of their colors.",
        );
        assert!(!s.contains("ColorsOf"), "{s}");
    }

    /// Locke, Treasure Hunter: "cast a spell from among those cards" after
    /// "create a Treasure token" casts from the milled cards, never the
    /// token ([cast-from-among-cards]).
    #[test]
    fn cast_from_among_cards_not_tokens() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, each player mills a card. If a land card was milled this way, create a Treasure token. Until end of turn, you may cast a spell from among those cards.",
        );
        assert!(
            s.contains("effect: [With { bind: [Objects { quant: Made, filter: Filter { alts: [], kind: None, posts: [], or: None } }], then: [Mill {"),
            "{s}"
        );
        // Near miss: an artifact sacrificed from among them is no card, so
        // the pool is still the nearest fit, the tokens.
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, each player mills a card. If a land card was milled this way, create two Treasure tokens. You may sacrifice an artifact from among them.",
        );
        assert!(s.contains("Mill { who: Each, n: N(1) }, With {"), "{s}");
    }

    /// White Sun's Twilight: a quoted ability's period ends the sentence,
    /// so the "If X is 5 or more" after it leads the next one, never trails
    /// the creation ([quote-ends-sentence]).
    #[test]
    fn quote_period_ends_the_sentence() {
        let s = bound_tree(
            "Sorcery",
            "You gain X life. Create X 1/1 colorless Phyrexian Mite artifact creature tokens with toxic 1 and \"This token can't block.\" If X is 5 or more, destroy all other creatures.",
        );
        assert!(
            s.contains(
                "If { order: Leading, cond: AmountIs { n: X, op: Ge, value: N(5) }, then: [Destroy"
            ) && !s.contains("order: Trailing"),
            "{s}"
        );
        // Near miss: a quote with no period of its own leaves the sentence
        // open, and the "if" trails the creation.
        let s = bound_tree(
            "Sorcery",
            "Create a 1/1 colorless Phyrexian Mite artifact creature token with \"This token can't block\" if X is 5 or more.",
        );
        assert!(s.contains("If { order: Trailing, cond: AmountIs"), "{s}");
    }

    /// Ghoulflesh: "is a black Zombie in addition to its other colors and
    /// types" adds the color and the type ([also-is-color]).
    #[test]
    fn also_is_a_color_and_a_type() {
        let s = bound_tree(
            "Enchantment — Aura",
            "Enchanted creature gets -1/-1 and is a black Zombie in addition to its other colors and types.",
        );
        assert!(
            s.contains("AlsoIs { what: Objects { quant: Enchanted")
                && s.contains("types: Listed([Color(Black), Subtype(\"zombie\")])"),
            "{s}"
        );
        // Near miss: with "its other types" alone the color would replace
        // its colors (CR 105.3), which `AlsoIs` can't say.
        let s = bound_tree(
            "Enchantment — Aura",
            "Enchanted creature gets -1/-1 and is a black Zombie in addition to its other types.",
        );
        assert!(!s.contains("AlsoIs"), "{s}");
    }

    /// Grimoire Thief, Kheru Mind-Eater: "You may look at cards exiled
    /// with this creature" is a static permission over the linked cards,
    /// and "from among those cards" after it is those cards for every item
    /// ([look-at-exiled-with]).
    #[test]
    fn look_at_cards_exiled_with() {
        let s = bound_tree(
            "Creature",
            "You may look at cards exiled with this creature.",
        );
        assert!(
            s.contains("Static([LookAt { who: You, what: Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(Objects { quant: SelfRef"),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "You may look at cards exiled with this creature, and you may play lands and cast spells from among those cards.",
        );
        assert!(
            s.matches("FromAmong(Objects { quant: Bound(0)").count() == 2
                && s.contains("Let { bind: [Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(")
                && !s.contains("}, Objects { quant: Plural, filter: Filter { alts: [[Type(\"land\")]]"),
            "{s}"
        );
        // Near miss: cards that aren't the ones this permanent exiled are
        // no linked look.
        let s = bound_tree(
            "Creature",
            "You may look at the top two cards of your library.",
        );
        assert!(!s.contains("LookAt {"), "{s}");
        // Keeper of the Lens: face-down permanents, looked at "any time".
        let s = bound_tree(
            "Artifact Creature",
            "You may look at face-down creatures you don't control any time.",
        );
        assert!(
            s.contains("Static([LookAt { who: You, what: Objects { quant: Plural, filter: Filter { alts: [[State(FaceDown), Type(\"creature\")]]"),
            "{s}"
        );
        // Near miss: without "any time" the look says no when.
        let s = bound_tree(
            "Artifact Creature",
            "You may look at face-down creatures you don't control.",
        );
        assert!(!s.contains("LookAt {"), "{s}");
    }

    /// Seven of Nine, Unassimilated: "unless you control five or more
    /// differently named lands" is five or more lands with different
    /// names ([differently-named-control]).
    #[test]
    fn you_control_differently_named_lands() {
        let s = bound_tree(
            "Creature",
            "At the beginning of your first main phase, draw a card. Then discard a card unless you control five or more differently named lands.",
        );
        assert!(
            s.contains("cond: Not(YouControl(Objects { quant: AtLeast(N(5)), filter: Filter { alts: [[Type(\"land\")]], kind: None, posts: [DifferentNames]"),
            "{s}"
        );
        // Near miss: with no "or more" the count is no floor, and nothing
        // reads it.
        let s = bound_tree(
            "Creature",
            "At the beginning of your first main phase, draw a card. Then discard a card unless you control five differently named lands.",
        );
        assert!(!s.contains("DifferentNames"), "{s}");
    }

    /// Moonlit Meditation: "The first time you would create one or more
    /// tokens each turn, you may instead …" replaces the first creation of
    /// each turn only ([first-time-would]).
    #[test]
    fn first_time_would_each_turn() {
        let s = bound_tree(
            "Enchantment — Aura",
            "The first time you would create one or more tokens each turn, you may instead create that many tokens that are copies of enchanted permanent.",
        );
        assert!(
            s.contains("Replacement { event: FirstTimeEachTurn(Creates { by: Player(You)")
                && s.contains("instead: [May { who: You, then: [CreateCopy { n: ThatMany"),
            "{s}"
        );
        // Near miss: with no "each turn" the first time is no limit the
        // tree can hold.
        let s = bound_tree(
            "Enchantment — Aura",
            "The first time you would create one or more tokens, you may instead create that many tokens that are copies of enchanted permanent.",
        );
        assert!(!s.contains("FirstTimeEachTurn"), "{s}");
    }

    /// Infernal Vessel, Guildsworn Prowler: "if it wasn't a Demon", "if it
    /// wasn't blocking" test the object as it was ([was-not-past]).
    #[test]
    fn wasnt_is_the_past_test_negated() {
        let s = bound_tree(
            "Creature",
            "When this creature dies, if it wasn't blocking, draw a card.",
        );
        assert!(
            s.contains("Past(Not(Is { what: Objects { quant: SelfRef")
                && s.contains("alts: [[State(Blocking)]]"),
            "{s}"
        );
        // Near miss: "sacrificed" is no quality the object had, and the
        // arm's filter refuses it.
        let s = bound_tree(
            "Creature",
            "When this creature dies, if it wasn't sacrificed, draw a card.",
        );
        assert!(!s.contains("Past(Not(Is"), "{s}");
        // Skizzik: the card's own kicker is `WasKicked`, negated, never a
        // second encoding through `Past(Not(Is))`.
        let s = bound_tree(
            "Creature",
            "At the beginning of the end step, if this creature wasn't kicked, sacrifice it.",
        );
        assert!(
            s.contains("Not(WasKicked)")
                && !s.contains("State(Kicked)")
                && s.contains("Sacrifice { who: You, what: Objects { quant: SelfRef"),
            "{s}"
        );
        // Sphinx of Lost Truths: "it" is the card, as "it was kicked" is.
        let s = bound_tree(
            "Creature",
            "When this creature enters, draw three cards. Then if it wasn't kicked, discard three cards.",
        );
        assert!(
            s.contains("Not(WasKicked)") && !s.contains("State(Kicked)"),
            "{s}"
        );
        // Ertai's Trickery: the trailing "if it was kicked" is the target
        // spell's kicker, bound to it.
        let s = bound_tree("Instant", "Counter target spell if it was kicked.");
        assert!(
            s.contains("cond: Past(Is { what: Objects { quant: Bound(0)")
                && s.contains("State(Kicked)")
                && !s.contains("WasKicked"),
            "{s}"
        );
        // Near miss: a clause about the card itself keeps the card's own
        // kicker.
        let s = bound_tree(
            "Creature",
            "At the beginning of your upkeep, sacrifice this creature if it was kicked.",
        );
        assert!(
            s.contains("WasKicked") && !s.contains("State(Kicked)"),
            "{s}"
        );
        // Near miss: another spell's kicker is no `WasKicked`, which holds
        // no object.
        let s = bound_tree(
            "Creature",
            "Whenever you cast a spell, if that spell wasn't kicked, draw a card.",
        );
        assert!(
            !s.contains("WasKicked") && s.contains("State(Kicked)"),
            "{s}"
        );
    }

    /// Valkyrie's Call: "It has flying and is an Angel in addition to its
    /// other types" is what "It's an Angel with flying …" says
    /// ([has-and-is]).
    #[test]
    fn has_keywords_and_is_a_type() {
        let s = bound_tree(
            "Sorcery",
            "Return target creature card from your graveyard to the battlefield. It has flying and is an Angel in addition to its other types.",
        );
        assert!(
            s.contains("IsNow { what: Objects { quant: Bound(0)")
                && s.contains("types: [Subtype(\"angel\")], keeps: OtherTypes, pt: None, gains: [Keyword { name: \"flying\", param: None }]"),
            "{s}"
        );
        // Near miss: with no "in addition to …" the types would replace
        // the old ones, which this arm doesn't read.
        let s = bound_tree(
            "Sorcery",
            "Return target creature card from your graveyard to the battlefield. It has flying and is an Angel.",
        );
        assert!(!s.contains("IsNow"), "{s}");
    }

    /// Ignis Scientia: "I've Come Up with a New Recipe! —", a flavour word
    /// of seven words ([label-length]).
    #[test]
    fn a_flavour_word_of_seven_words() {
        let s = bound_tree(
            "Creature",
            "I've Come Up with a New Recipe! — {1}{G}{U}, {T}: Exile target card from a graveyard. If a creature card was exiled this way, create a Food token.",
        );
        assert!(
            s.contains("Labelled { label: \"i've come up with a new recipe!\""),
            "{s}"
        );
        // Near miss: eight words before the dash are no label.
        let s = bound_tree(
            "Creature",
            "I've Come Up with a Very New Recipe! — {1}{G}{U}, {T}: Exile target card from a graveyard. If a creature card was exiled this way, create a Food token.",
        );
        assert!(!s.contains("Labelled"), "{s}");
    }

    /// Claim the Kingdom-kin: "put a +1/+1 counter on target creature you
    /// control and a plan counter on this enchantment" is two puts, one
    /// verb ([put-and-put]).
    #[test]
    fn put_counters_on_one_and_counters_on_another() {
        let s = bound_tree(
            "Enchantment",
            "Whenever a land you control enters, put a +1/+1 counter on target creature you control and a plan counter on this enchantment.",
        );
        assert!(
            s.contains("effect: [PutCounters { n: N(1), kind: \"+1/+1\", on: Objects { quant: Target { n: N(1), up_to: false }")
                && s.contains("PutCounters { n: N(1), kind: \"plan\", on: Objects { quant: SelfRef"),
            "{s}"
        );
        // Near miss: more after the second put is no pair this rule reads.
        let s = bound_tree(
            "Enchantment",
            "Whenever a land you control enters, put a +1/+1 counter on target creature you control and a plan counter on this enchantment for each Forest you control.",
        );
        assert!(!s.contains("kind: \"plan\""), "{s}");
    }

    /// Doran, the Siege Tower: "assigns combat damage equal to its toughness
    /// rather than its power" ([damage-by-toughness]).
    #[test]
    fn assigns_damage_by_toughness() {
        let s = bound_tree(
            "Creature",
            "Each creature you control assigns combat damage equal to its toughness rather than its power.",
        );
        assert!(s.contains("rule: AssignsDamageByToughness"), "{s}");
        // Near miss: the other way round is the rule itself (CR 510.1a),
        // and no card says it.
        let s = bound_tree(
            "Creature",
            "Each creature you control assigns combat damage equal to its power rather than its toughness.",
        );
        assert_eq!(s, "[None]");
    }

    /// Prized Unicorn, Roar of Challenge: "All creatures able to block X
    /// do so" is a blocking requirement on X's would-be blockers, a static
    /// or an effect for this turn ([all-able-block]).
    #[test]
    fn all_creatures_able_to_block_do_so() {
        let s = bound_tree(
            "Creature",
            "All creatures able to block this creature do so.",
        );
        assert!(
            s.contains("Static([Restrict { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, rule: MustBeBlockedByAll(Filter { alts: [[Type(\"creature\")]]"),
            "{s}"
        );
        let s = bound_tree(
            "Sorcery",
            "All creatures able to block target creature this turn do so.",
        );
        assert!(
            s.contains("rule: MustBeBlockedByAll(") && s.contains("dur: ThisTurn"),
            "{s}"
        );
        // Near miss: a permanent's line with "this turn" is an effect with
        // no cost or trigger to make it happen, not the static.
        let s = bound_tree(
            "Creature",
            "All creatures able to block this creature this turn do so.",
        );
        assert_eq!(s, "[None]");
    }

    /// Mogg Flunkies: "can't attack or block alone" is one restriction on
    /// both declarations, not "can't attack or block" with a word left
    /// over ([alone]).
    #[test]
    fn cant_attack_or_block_alone() {
        let s = bound_tree("Creature", "This creature can't attack or block alone.");
        assert!(s.contains("rule: CantAttackOrBlockAlone"), "{s}");
        let s = bound_tree("Creature", "This creature can't block alone.");
        assert!(s.contains("rule: CantBlockAlone"), "{s}");
        // Near miss: no card says it for a turn, and the static rule is not
        // an effect with a duration.
        let s = bound_tree("Creature", "This creature can't attack alone this turn.");
        assert_eq!(s, "[None]");
    }

    /// Anvil of Bogardan, Reliquary Tower: whose hand has no maximum size
    /// ([no-max-hand-size]).
    #[test]
    fn players_have_no_maximum_hand_size() {
        let s = bound_tree("Artifact", "Players have no maximum hand size.");
        assert_eq!(s, "[Some(Static([NoMaxHandSize(Each)]))]");
        let s = bound_tree("Land", "You have no maximum hand size.");
        assert_eq!(s, "[Some(Static([NoMaxHandSize(You)]))]");
        // Near miss: no card gives only its opponents no maximum hand size.
        let s = bound_tree("Artifact", "Your opponents have no maximum hand size.");
        assert_eq!(s, "[None]");
    }

    /// Rabid Elephant, Knight of Dusk, Arc Spitter: "creature blocking it"
    /// names the attacker it blocks ([blocking-object]).
    #[test]
    fn creatures_blocking_it() {
        let s = bound_tree(
            "Creature",
            "{B}{B}: Destroy target creature blocking this creature.",
        );
        assert!(
            s.contains("posts: [BlockWith { other: Objects { quant: SelfRef"),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "Whenever this creature becomes blocked, each creature blocking it gets -1/-1 until end of turn.",
        );
        assert!(s.contains("quant: Each, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [BlockWith { other: Objects { quant: SelfRef"), "{s}");
        let s = bound_tree(
            "Creature",
            "{1}: This creature deals 1 damage to target creature that's blocking it.",
        );
        assert!(
            s.contains("posts: [BlockWith { other: Objects { quant: SelfRef"),
            "{s}"
        );
        // Near misses: "that's blocking" with no attacker after it, and
        // "blocking" after the noun with nothing after it, are the state
        // alone.
        let s = bound_tree("Creature", "{1}: Destroy target creature that's blocking.");
        assert!(s.contains("posts: [Blocking]"), "{s}");
        let s = bound_tree("Creature", "{1}: Destroy target creature blocking.");
        assert!(
            s.contains("State(Blocking)") && !s.contains("BlockWith"),
            "{s}"
        );
    }

    /// Kjeldoran Frostbeast, Wall of Nets: the other sides of a block
    /// ([blocking-object]).
    #[test]
    fn creatures_blocking_or_blocked_by_it() {
        let s = bound_tree(
            "Creature",
            "At end of combat, destroy all creatures blocking or blocked by this creature.",
        );
        assert!(
            s.contains("how: Either") && s.contains("BlockWith { other: Objects { quant: SelfRef"),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "At end of combat, exile all creatures blocked by this creature.",
        );
        assert!(s.contains("how: BlockedBy"), "{s}");
        // Near miss: "blocked by" a described creature names no one
        // attacker or blocker.
        let s = bound_tree(
            "Creature",
            "At end of combat, destroy all creatures blocked by a Wall.",
        );
        assert!(!s.contains("BlockWith"), "{s}");
    }

    /// One Thousand Lashes, Unstable Mutation: "the upkeep of enchanted
    /// creature's controller" is that player's upkeep ([upkeep-of-controller]).
    #[test]
    fn each_step_names_no_player_unlike_each_players() {
        // [each-step-names-no-player]: the same steps (CR 500.1, 102.1),
        // but only "each player's" names the player whose step it is.
        for (text, whose) in [
            ("At the beginning of each end step, each opponent loses life equal to the life that player lost this turn.", "EndStep(EachTurns)"),
            ("At the beginning of the end step, each opponent loses life equal to the life that player lost this turn.", "EndStep(EachTurns)"),
            ("At the beginning of each upkeep, each player draws a card.", "Upkeep(EachTurns)"),
            ("At the beginning of each combat, each player draws a card.", "Combat(EachTurns)"),
            ("At the beginning of each player's end step, that player loses 1 life.", "EndStep(Each)"),
            ("At the beginning of each player's upkeep, that player loses 1 life.", "Upkeep(Each)"),
            ("At the beginning of each player's draw step, that player draws an additional card.", "DrawStep(Each)"),
        ] {
            let s = bound_tree("Enchantment", text);
            assert!(s.contains(&format!("At({whose})")), "{text}: {s}");
        }
    }

    #[test]
    fn step_of_enchanted_permanents_controller() {
        let s = bound_tree(
            "Enchantment — Aura",
            "At the beginning of the upkeep of enchanted creature's controller, that player loses 1 life.",
        );
        assert!(
            s.contains("At(Upkeep(ControllersOf(Objects { quant: Enchanted"),
            "{s}"
        );
        assert!(s.contains("LoseLife { who: That"), "{s}");
        let s = bound_tree(
            "Enchantment — Aura",
            "At the beginning of the end step of enchanted creature's controller, that player sacrifices that creature.",
        );
        assert!(
            s.contains("At(EndStep(ControllersOf(Objects { quant: Introduced(0)"),
            "{s}"
        );
        assert!(
            s.contains("Sacrifice { who: That, what: Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: a target is chosen only as the trigger goes on the
        // stack, so no step waits on its controller.
        let s = bound_tree(
            "Enchantment — Aura",
            "At the beginning of the upkeep of target creature's controller, that player loses 1 life.",
        );
        assert_eq!(s, "[None]");
    }

    /// Firebender Ascension, Strict Proctor: another ability triggering is
    /// the event, and "that ability" is it ([causes-trigger]).
    #[test]
    fn ability_triggering_is_the_event() {
        let s = bound_tree(
            "Enchantment",
            "Whenever a creature you control attacking causes a triggered ability of that creature to trigger, you may copy that ability.",
        );
        assert!(
            s.contains("When(CausesTrigger { cause: Attacks(Objects { quant: Introduced(1)"),
            "{s}"
        );
        assert!(s.contains("of: Some(Objects { quant: Bound(1)"), "{s}");
        assert!(s.contains("Copy { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Ability)"), "{s}");
        let s = bound_tree(
            "Creature",
            "Whenever a permanent entering causes a triggered ability to trigger, counter that ability unless its controller pays {2}.",
        );
        assert!(s.contains("CausesTrigger { cause: Enters {"), "{s}");
        assert!(s.contains("of: None"), "{s}");
        // Near misses: blocking is no cause the gerund reader takes, and an
        // activated ability never triggers.
        for text in [
            "Whenever a creature you control blocking causes a triggered ability of that creature to trigger, you may copy that ability.",
            "Whenever a creature you control attacking causes an activated ability of that creature to trigger, you may copy that ability.",
        ] {
            assert_eq!(bound_tree("Enchantment", text), "[None]", "{text}");
        }
    }

    /// Teysa Karlov, Krang, Dr. Beverly Crusher: the gerund that causes the
    /// trigger is its event ([additional-trigger]).
    #[test]
    fn additional_trigger_dying_drawing_gaining() {
        let tail = "causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.";
        for (cause, want) in [
            ("a creature dying", "cause: Some(Dies(Objects { quant: One, filter: Filter { alts: [[Type(\"creature\")]]"),
            ("a player drawing a card", "cause: Some(Draws(APlayer))"),
            ("you gaining life", "cause: Some(GainsLife(You))"),
        ] {
            let s = bound_tree("Creature", &format!("If {cause} {tail}"));
            assert!(s.contains(want), "{s}");
        }
        // Near misses: a death in combat and a draw of two are no event the
        // gerund names, so the line stays unread.
        for cause in ["a creature dying in combat", "a player drawing two cards"] {
            let s = bound_tree("Creature", &format!("If {cause} {tail}"));
            assert_eq!(s, "[None]", "{cause}");
        }
    }

    /// Pathrazer of Ulamog: "can't be blocked except by three or more
    /// creatures" ([blocked-by-at-least]).
    #[test]
    fn blocked_only_by_three_or_more() {
        let s = bound_tree(
            "Creature",
            "This creature can't be blocked except by three or more creatures.",
        );
        assert!(s.contains("rule: CantBeBlockedByFewerThan(3)"), "{s}");
        // Near miss: "one or more" restricts nothing a block could do, and
        // no card says it.
        let s = bound_tree(
            "Creature",
            "This creature can't be blocked except by one or more creatures.",
        );
        assert!(!s.contains("CantBeBlockedByFewerThan"), "{s}");
    }

    /// Hamlet Vanguard: "enters with two +1/+1 counters on it for each
    /// other nontoken Human you control" is twice that count
    /// ([counters-for-each]).
    #[test]
    fn enters_with_two_counters_for_each() {
        let s = bound_tree(
            "Creature",
            "This creature enters with two +1/+1 counters on it for each other Beast you control.",
        );
        assert!(
            s.contains("EntersWithCounters { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, n: Twice(CountOf(Objects { quant: Plural, filter: Filter { alts: [[State(Other), Subtype(\"beast\")]]"),
            "{s}"
        );
        // Near miss: no card says four for each, and no amount says four
        // times another.
        let s = bound_tree(
            "Creature",
            "This creature enters with four +1/+1 counters on it for each other Beast you control.",
        );
        assert_eq!(s, "[None]");
    }

    /// Mimeoplasm, Revered One, Torgal: "It enters with three +1/+1
    /// counters on it for each creature card exiled this way" is one
    /// replacement putting three times the count on the card, never a loop
    /// over what it counts ([counters-for-each], [as-enters-it-is-the-card]).
    #[test]
    fn it_enters_with_counters_for_each() {
        let s = bound_tree(
            "Creature",
            "As this creature enters, exile up to two creature cards from your graveyard. It enters with three +1/+1 counters on it for each creature card exiled this way.",
        );
        assert!(
            s.contains("EntersWithCounters { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, n: Thrice(CountOf(Objects { quant: Plural, filter: Filter { alts: [[Type(\"creature\")]], kind: Some(Card), posts: [Marked(Exiled)]"),
            "{s}"
        );
        assert!(!s.contains("ForEach"), "{s}");
        let s = bound_tree(
            "Creature",
            "Whenever you cast your first Human creature spell each turn, that creature enters with an additional +1/+1 counter on it for each Dog you control.",
        );
        assert!(s.contains("n: Additional(CountOf(Objects { quant: Plural, filter: Filter { alts: [[Subtype(\"dog\")]]"), "{s}");
        assert!(!s.contains("ForEach"), "{s}");
        // Near miss: four for each is no amount, so the line stays unread
        // rather than becoming a loop.
        let s = bound_tree(
            "Creature",
            "As this creature enters, exile up to two creature cards from your graveyard. It enters with four +1/+1 counters on it for each creature card exiled this way.",
        );
        assert_eq!(s, "[None]");
    }

    /// Devouring Hellion: "As this creature enters, you may sacrifice …. If
    /// you do, it enters with twice that many +1/+1 counters on it": the
    /// entering object is the card ([as-enters-it-is-the-card]).
    #[test]
    fn as_this_enters_it_enters_is_the_card() {
        let s = bound_tree(
            "Creature",
            "As this creature enters, you may sacrifice any number of creatures. If you do, it enters with twice that many +1/+1 counters on it.",
        );
        assert!(
            s.contains("IfYouDo([EntersWithCounters { what: Objects { quant: SelfRef"),
            "{s}"
        );
        // Near miss: as another creature enters, the card is not what
        // enters, so "it" is left to the resolver.
        let s = bound_tree(
            "Creature",
            "As another creature you control enters, you may exile a creature card from your graveyard. If you do, it enters with a +1/+1 counter on it.",
        );
        assert!(s.contains("AsEnters"), "{s}");
        assert!(
            !s.contains("EntersWithCounters { what: Objects { quant: SelfRef"),
            "{s}"
        );
    }

    /// Knight-Errant of Eos: "You may reveal up to two creature cards …,
    /// where X is …. Put the revealed cards into your hand, then shuffle."
    /// The put and the shuffle happen whether or not anything was revealed
    /// ([rest-outside-may]), and the `Where` goes around the "may" so the
    /// binder its X chooses stays inside it ([where-x-binds]).
    #[test]
    fn revealed_cards_after_may_are_not_its() {
        let s = bound_tree(
            "Creature",
            "When this creature enters, look at the top six cards of your library. You may reveal up to two creature cards with mana value X or less from among them, where X is the number of creatures you control. Put the revealed cards into your hand, then shuffle.",
        );
        assert!(
            s.contains("then: [May { who: You, then: [Reveal { who: You, what: Objects { quant: Introduced(0), filter: Filter { alts: [], kind: None, posts: [], or: None } } }] }, Move {"),
            "{s}"
        );
        assert!(s.contains("Where { then: [With {"), "{s}");
        // Near miss: "that card" names the one revealed, which exists only
        // if the option was taken, so the sentence is the option's.
        let s = bound_tree(
            "Creature",
            "When this creature enters, look at the top six cards of your library. You may reveal a creature card from among them. Put that card into your hand, then shuffle.",
        );
        assert!(s.contains("then: [Reveal { who: You, what: Objects { quant: Introduced(0), filter: Filter { alts: [], kind: None, posts: [], or: None } } }, Move {"), "{s}");
        // Near miss: "If you do" answers the "may", so the `Where` stays
        // inside it.
        let s = bound_tree(
            "Creature",
            "When this creature enters, look at the top six cards of your library. You may reveal up to two creature cards with mana value X or less from among them, where X is the number of creatures you control. If you do, put the revealed cards into your hand, then shuffle.",
        );
        assert!(s.contains("May { who: You, then: [Where {"), "{s}");
    }

    /// Venerated Loxodon: "each creature that convoked it" is each creature
    /// tapped to pay for this spell's cost ([convoked]).
    #[test]
    fn creatures_that_convoked_it() {
        let s = bound_tree(
            "Creature",
            "When this creature enters, put a +1/+1 counter on each creature that convoked it.",
        );
        assert!(
            s.contains("on: Objects { quant: Each, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Convoked(Objects { quant: SelfRef"),
            "{s}"
        );
        // Near miss: what a creature convoked is this card, said as "it" or
        // "this spell", never another spell.
        let s = bound_tree(
            "Creature",
            "When this creature enters, put a +1/+1 counter on each creature that convoked a spell.",
        );
        assert!(!s.contains("Convoked"), "{s}");
    }

    /// Boarded Window: "Creatures attacking you" is the post "that are
    /// attacking you" with the relative clause reduced ([attacking-player]).
    #[test]
    fn creatures_attacking_you() {
        let s = bound_tree("Artifact", "Creatures attacking you get -1/-0.");
        assert_eq!(
            s,
            "[Some(Static([Modify { what: Objects { quant: Plural, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [AttackingPlayer(You)], or: None } }, pt: Some(Pt { power: N(-1), toughness: N(0), signed: true }), has: [], per: None }]))]"
        );
        // Near miss: "attacking your opponents" is any one of them, which
        // the corpus says as `AnOpponent` ("one of your opponents"); the
        // plural player is not read here.
        let s = bound_tree(
            "Creature",
            "Creatures attacking your opponents have double strike.",
        );
        assert_eq!(s, "[None]");
    }

    /// The Water Crystal, Bruvac: "If an opponent would mill one or more
    /// cards" is one mill, whose cards "that many" counts
    /// ([mill-one-or-more]).
    #[test]
    fn would_mill_one_or_more() {
        let s = bound_tree(
            "Artifact",
            "If an opponent would mill one or more cards, they mill that many cards plus four instead.",
        );
        assert_eq!(
            s,
            "[Some(Static([Replacement { event: MillsOneOrMore(AnOpponent), instead: [Mill { who: That, n: Plus(ThatMany, 4) }] }]))]"
        );
        // Near miss: "would mill a card" names each card, not one mill of
        // one or more, and is not read as this event.
        let s = bound_tree(
            "Artifact",
            "If an opponent would mill a card, they mill two cards instead.",
        );
        assert!(!s.contains("MillsOneOrMore"), "{s}");
    }

    /// The Lord of Pain: "choose another target player" after a player
    /// casts is a player other than the caster, never other than the card
    /// ([other-target-player]).
    #[test]
    fn another_target_player_is_not_the_caster() {
        let s = bound_tree(
            "Creature",
            "Whenever a player casts their first spell each turn, choose another target player. Some Card deals damage equal to that spell's mana value to the chosen player.",
        );
        assert!(
            s.contains("Choose(Objects(Objects { quant: Target { n: N(1), up_to: false }, filter: Filter { alts: [[OtherThanPlayer(That)]], kind: Some(Player)"),
            "{s}"
        );
        // Near miss: "another target creature" after the same trigger is
        // other than the card, as before.
        let s = bound_tree(
            "Creature",
            "Whenever a player casts their first spell each turn, choose another target creature. Some Card deals damage equal to that spell's mana value to the chosen creature.",
        );
        assert!(
            s.contains("OtherTarget { n: N(1), up_to: false, than: Source }")
                && !s.contains("OtherThanPlayer"),
            "{s}"
        );
    }

    /// Oath of Druids: the target player's filter compares creature counts
    /// with the player choosing, and "the first player" is that player
    /// ([controls-more-than], [first-player-chose]).
    #[test]
    fn oath_of_druids() {
        let s = bound_tree(
            "Enchantment",
            "At the beginning of each player's upkeep, that player chooses target player who controls more creatures than they do and is their opponent. The first player may reveal cards from the top of their library until they reveal a creature card. If the first player does, that player puts that card onto the battlefield and all other cards revealed this way into their graveyard.",
        );
        assert!(
            s.contains("posts: [ControlsMoreThan { what: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [], or: None }, than: That }, OpponentOf(That)]")
                && s.contains("May { who: That, then: [UntilFound { who: That"),
            "{s}"
        );
        // Near miss: "and is your opponent" is not read.
        let s = bound_tree(
            "Enchantment",
            "At the beginning of each player's upkeep, that player chooses target player who controls more creatures than they do and is your opponent.",
        );
        assert_eq!(s, "[None]");
        // Near miss: with no player choosing a target player before it,
        // "the first player" is not that player.
        let s = bound_tree(
            "Sorcery",
            "Target player draws a card. The first player discards a card.",
        );
        assert_eq!(s, "[None]");
    }

    /// Oath of Scholars, Consuming Tide: "who has more cards in hand than
    /// they do" qualifies the player as "controls more" does
    /// ([controls-more-than]).
    #[test]
    fn has_more_than_post() {
        let s = bound_tree(
            "Sorcery",
            "Draw a card for each opponent who has more cards in their hand than you.",
        );
        assert!(
            s.contains("posts: [HasMoreThan { what: CardsInHand, than: You }]"),
            "{s}"
        );
        // Near miss: "more artifacts" is no holding this post reads (a
        // player controls them). Poison counters are one since b107
        // ([player-has-counters]).
        let s = bound_tree(
            "Sorcery",
            "Draw a card for each opponent who has more artifacts than you.",
        );
        assert!(!s.contains("HasMoreThan"), "{s}");
    }

    /// Aragorn, Company Leader: "those kinds of counters" are the counters
    /// the trigger's event put, bound by it ([backref]).
    #[test]
    fn those_kinds_of_counters_bind_the_event() {
        let s = bound_tree(
            "Creature",
            "Whenever you put one or more counters on Some Card, put one of each of those kinds of counters on up to one other target creature.",
        );
        assert!(
            s.contains("Let { bind: [Objects { quant: AtLeast(N(1)), filter: Filter { alts: [], kind: Some(Counter(None))")
                && s.contains("those: Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Counter(None))")
                && !s.contains("Unresolved"),
            "{s}"
        );
        // Near miss: with no counters put, "those kinds of counters" has
        // nothing to name; the creature that died is no counter.
        let s = bound_tree(
            "Creature",
            "Whenever another creature you control dies, put one of each of those kinds of counters on up to one other target creature.",
        );
        assert!(
            s.contains("those: Objects { quant: Unresolved(Antecedent)"),
            "{s}"
        );
    }

    /// Special Move: a reference in one mode never means an object said in
    /// another, and "other" excludes only its own mode's earlier targets
    /// ([mode-scope]).
    #[test]
    fn modes_are_scoped() {
        let s = bound_tree(
            "Instant",
            "Choose two —\n• Dash Attack — Put two +1/+1 counters on target attacking or blocking creature you control.\n• Foot Toss — Target creature you control deals damage equal to its power to any other target. Then sacrifice it.",
        );
        // One binder, Foot Toss's own creature; Dash Attack's target is no
        // candidate for "it".
        assert!(
            s.contains("Let { bind: [Objects { quant: Target { n: N(1), up_to: false }, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(You)], or: None } }], ability")
                && s.contains("Sacrifice { who: You, what: Objects { quant: Bound(0)")
                && s.contains("AnyOtherTarget { n: N(1), up_to: false, than: EarlierTargets }"),
            "{s}"
        );
        // Near miss: with no target before it in its own mode, "other" is
        // other than the source, though another mode said a target.
        let s = bound_tree(
            "Instant",
            "Choose two —\n• Put two +1/+1 counters on target creature you control.\n• Some Card deals 2 damage to any other target.",
        );
        assert!(
            s.contains("AnyOtherTarget { n: N(1), up_to: false, than: Source }"),
            "{s}"
        );
        // Near miss: a second effect in the same mode still refers back to
        // its own mode's target.
        let s = bound_tree(
            "Instant",
            "Choose one —\n• Tap target creature. It doesn't untap during its controller's next untap step.\n• Draw a card.",
        );
        assert!(s.contains("Bound(0)"), "{s}");
    }

    /// Colfenor: a graveyard target after a death the trigger names is other
    /// than the dead creature's card ([other-target-than-the-dead]).
    #[test]
    fn other_target_than_the_dead() {
        let s = bound_tree(
            "Creature",
            "Whenever Some Card or another creature you control dies, return up to one other target creature card from your graveyard to your hand.",
        );
        assert!(
            s.contains("Target { n: N(1), up_to: true }, filter: Filter { alts: [[OtherThan(Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: the same death, but the target is on the battlefield,
        // where the dead creature isn't: "another" stays other than the
        // source.
        let s = bound_tree(
            "Creature",
            "Whenever another creature you control dies, put a +1/+1 counter on another target creature you control.",
        );
        assert!(
            s.contains("OtherTarget { n: N(1), up_to: false, than: Source }")
                && !s.contains("OtherThan("),
            "{s}"
        );
        // Near miss: a graveyard target after a cast, not a death.
        let s = bound_tree(
            "Creature",
            "Whenever you cast a creature spell, return up to one other target creature card from your graveyard to your hand.",
        );
        assert!(
            s.contains("OtherTarget {") && !s.contains("OtherThan("),
            "{s}"
        );
    }

    /// Shower of Coals, Pinnacle of Rage: "each of up to three targets",
    /// "each of two targets" are targets of any kind ([each-of-targets]).
    #[test]
    fn each_of_n_targets_of_any_kind() {
        let s = bound_tree(
            "Sorcery",
            "Some Card deals 2 damage to each of up to three targets.",
        );
        assert!(s.contains("AnyTarget { n: N(3), up_to: true }"), "{s}");
        let s = bound_tree(
            "Sorcery",
            "Some Card deals 3 damage to each of two targets.",
        );
        assert!(s.contains("AnyTarget { n: N(2), up_to: false }"), "{s}");
        // "other targets" says what they are other than, which `AnyTarget`
        // doesn't hold: `AnyOtherTarget` does (Drakuseth, b129).
        let s = bound_tree(
            "Sorcery",
            "Some Card deals 2 damage to each of up to three other targets.",
        );
        assert!(
            s.contains("AnyOtherTarget { n: N(3), up_to: true, than: Source }"),
            "{s}"
        );
    }

    /// Alharu: "each of up to two other target creatures" is those targets
    /// ([each-of-targets]).
    #[test]
    fn each_of_up_to_two_other_target_creatures() {
        let s = bound_tree(
            "Creature",
            "When this creature enters, put a +1/+1 counter on each of up to two other target creatures.",
        );
        assert!(
            s.contains("quant: OtherTarget { n: N(2), up_to: true, than: Source }"),
            "{s}"
        );
        // Near miss: "other" creatures that aren't targets.
        let s = bound_tree(
            "Creature",
            "When this creature enters, put a +1/+1 counter on each of up to two other creatures.",
        );
        assert!(!s.contains("OtherTarget"), "{s}");
        // Since b142 it reads as up to two chosen ones ([each-of-chosen]).
        assert!(s.contains("quant: UpTo(N(2))"), "{s}");
    }

    /// Hinata: "Spells you cast cost {1} less to cast for each target" counts
    /// each spell's own targets ([targets-beyond-the-first]).
    #[test]
    fn spells_cost_less_for_each_target() {
        let s = bound_tree(
            "Creature",
            "Spells you cast cost {1} less to cast for each target.",
        );
        assert!(
            s.contains("per: NumberOfTargets(Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: cards in a hand have no targets.
        let s = bound_tree(
            "Creature",
            "Creature cards in your hand cost {1} less to cast for each target.",
        );
        assert!(!s.contains("NumberOfTargets"), "{s}");
    }

    /// Silent Arbiter, Crawlspace: a bound on how many creatures one
    /// declaration holds ([no-more-than-declared]).
    #[test]
    fn no_more_than_n_creatures_can_attack_each_combat() {
        let s = bound_tree(
            "Artifact Creature",
            "No more than one creature can attack each combat.",
        );
        assert!(
            s.contains("AtMostDeclared { n: 1, decl: Attackers { at: None } }"),
            "{s}"
        );
        let s = bound_tree(
            "Enchantment",
            "No more than two creatures can attack you each combat.",
        );
        assert!(
            s.contains("AtMostDeclared { n: 2, decl: Attackers { at: Some(Player(You)) } }"),
            "{s}"
        );
        let s = bound_tree(
            "Artifact Creature",
            "No more than one creature can block each combat.",
        );
        assert!(s.contains("AtMostDeclared { n: 1, decl: Blockers }"), "{s}");
        // Near miss: only creatures attack or block.
        let s = bound_tree(
            "Artifact Creature",
            "No more than one land can attack each combat.",
        );
        assert!(!s.contains("AtMostDeclared"), "{s}");
    }

    /// Pit Imp, Sewer Rats: "Activate no more than twice each turn" is the
    /// count of "Activate only twice each turn" ([limits]).
    #[test]
    fn activate_no_more_than_n_times_each_turn() {
        let s = bound_tree(
            "Creature",
            "{B}: Some Card gets +1/+0 until end of turn. Activate no more than twice each turn.",
        );
        assert!(s.contains("limits: [TimesPerTurn(2)]"), "{s}");
        let s = bound_tree("Creature", "{B}: Some Card gets +1/+0 until end of turn. Activate no more than three times each turn.");
        assert!(s.contains("limits: [TimesPerTurn(3)]"), "{s}");
        // Near miss: a count of something else is no limit on activations.
        let s = bound_tree("Creature", "{B}: Some Card gets +1/+0 until end of turn. Activate no more than three creatures each turn.");
        assert!(!s.contains("TimesPerTurn"), "{s}");
    }

    /// Old-Growth Troll: inside an outer quote, an inner quoted ability with
    /// no period ends at its closing quote, told by what follows it.
    #[test]
    fn a_nested_quoted_ability_with_no_period_ends_at_its_quote() {
        let pre = "When Some Card dies, return it to the battlefield. It's an Aura enchantment with enchant Forest you control and ";
        let s = bound_tree(
            "Creature",
            &format!("{pre}\"Enchanted Forest has '{{T}}: Add {{G}}{{G}}' and '{{1}}, {{T}}, Sacrifice this land: Create a tapped 4/4 green Troll Warrior creature token with trample.'\""),
        );
        assert_eq!(s.matches("HasAbility").count(), 2, "{s}");
        // Near miss: "or" between the inner quoted abilities grants no
        // second one.
        let s = bound_tree(
            "Creature",
            &format!("{pre}\"Enchanted Forest has '{{T}}: Add {{G}}{{G}}' or '{{1}}, {{T}}, Sacrifice this land: Draw a card.'\""),
        );
        assert!(s.matches("HasAbility").count() < 2, "{s}");
    }

    /// Bronzehide Lion: the objects an enchant keyword describes are a
    /// quality, so a later "it" is the returned card ([binders]).
    #[test]
    fn a_granted_keywords_objects_introduce_nothing() {
        let s = bound_tree(
            "Creature",
            "When Some Card dies, return it to the battlefield. It's an Aura enchantment with enchant creature you control and \"{G}{W}: Enchanted creature gains indestructible until end of turn,\" and it loses all other abilities.",
        );
        // The loss is the returned Lion's, lacked as it enters ([as-it-enters]).
        assert!(s.contains("IsNow { what: Objects { quant: SelfRef"), "{s}");
        assert!(
            s.contains("loses: [All { other: true, of: Abilities }] }"),
            "{s}"
        );
        assert!(!s.contains("With {"), "{s}");
        // Near miss: a target the effect names beside the keyword still
        // introduces, and "it" after it is that target.
        let s = bound_tree(
            "Instant",
            "Target creature you control gains protection from creatures your opponents control until end of turn. Untap it.",
        );
        assert!(
            s.contains("Untap(Objects { quant: Bound(0)") || s.contains("quant: Introduced(0)"),
            "{s}"
        );
        assert!(!s.contains("SelfRef"), "{s}");
    }

    /// Bronzehide Lion, Harold and Bob: what an object is as it enters may
    /// have a quoted ability after its keywords; Lithoform Blight, Nerd
    /// Rage: "has "A" and "B"" is one grant per quoted ability.
    #[test]
    fn is_now_with_a_quoted_ability_and_two_quoted_grants() {
        let s = bound_tree(
            "Creature",
            "When Some Card dies, return it to the battlefield. It's an Aura enchantment with enchant creature you control and \"{G}{W}: Enchanted creature gains indestructible until end of turn.\"",
        );
        assert!(s.contains("gains: [Keyword { name: \"enchant\""), "{s}");
        assert!(s.contains("abilities: [Activated"), "{s}");
        // Near miss: keywords alone after "with", no quoted ability, is
        // not this arm's (only a sized IsNow takes bare keywords).
        let s = bound_tree(
            "Creature",
            "When Some Card dies, return it to the battlefield. It's an Aura enchantment with enchant creature you control.",
        );
        assert_eq!(s, "[None]");
        let s = bound_tree(
            "Enchantment — Aura",
            "Enchanted creature has \"You have no maximum hand size\" and \"{T}: Draw a card.\"",
        );
        assert_eq!(s.matches("HasAbility").count(), 2, "{s}");
        // Near miss: "or" between quoted abilities grants no second one.
        let s = bound_tree(
            "Enchantment — Aura",
            "Enchanted creature has \"You have no maximum hand size\" or \"{T}: Draw a card.\"",
        );
        assert!(s.matches("HasAbility").count() < 2, "{s}");
    }

    /// Springjack Shepherd: a trailing "for each" mana symbol of permanents
    /// a player controls counts those symbols, which is not devotion: CR
    /// 700.5a's devotion also takes in what modifies it ([mana-symbols-in]).
    #[test]
    fn a_trailing_for_each_mana_symbol_of_permanents_you_control_counts_symbols() {
        let s = bound_tree(
            "Creature",
            "When Some Card enters, create a 0/1 white Goat creature token for each white mana symbol in the mana costs of permanents you control.",
        );
        assert!(s.contains("n: CountOf(Objects { quant: Plural, filter: Filter { alts: [[Color(White)]], kind: Some(ManaSymbol), posts: [InManaCostOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Permanent), posts: [Controller(You)]"), "{s}");
        assert!(!s.contains("Devotion"), "{s}");
        // Near miss: text that says "devotion" is devotion.
        let s = bound_tree(
            "Creature",
            "When Some Card enters, create a 0/1 white Goat creature token for each white mana symbol in your devotion to white.",
        );
        assert!(!s.contains("ManaSymbol"), "{s}");
        let s = bound_tree(
            "Creature",
            "When Some Card enters, you gain life equal to your devotion to white.",
        );
        assert!(
            s.contains("Devotion { who: You, to: Listed([White]) }"),
            "{s}"
        );
    }

    /// Baron Helmut Zemo: the black mana symbols bound the cards chosen
    /// between them, and "up to three of the copies" picks from the copies
    /// just made ([mana-symbols-in]).
    #[test]
    fn mana_symbols_among_the_chosen_and_up_to_n_of_the_copies() {
        let s = bound_tree(
            "Legendary Creature",
            "Exile any number of black cards from your graveyard with fifteen or more black mana symbols among their mana costs: Copy those exiled cards. You may cast up to three of the copies without paying their mana costs.",
        );
        assert!(
            s.contains(
                "posts: [In(Graveyard(You)), Total(Compare { stat: ManaSymbols(Black), op: Ge, value: N(15) })]"
            ),
            "{s}"
        );
        assert!(s.contains("Cast { verb: Cast, what: Objects { quant: UpTo(N(3)), filter: Filter { alts: [], kind: None, posts: [FromAmong(Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Copy)"), "{s}");
        // Near miss: "among them" with no mana costs is no count of
        // symbols, and the arm refuses it.
        let s = bound_tree(
            "Legendary Creature",
            "Exile any number of black cards from your graveyard with fifteen or more black mana symbols among them: Draw a card.",
        );
        assert_eq!(s, "[None]");
        // Near miss: "up to two of" before the card's own name names no
        // set to pick from.
        let s = bound_tree("Sorcery", "Exile up to two of Some Card.");
        assert!(!s.contains("UpTo(N(2))"), "{s}");
    }

    /// Merry, Esquire of Rohan: "you attack with ~ and another legendary
    /// creature" is this creature and one other attacker
    /// ([self-and-another]).
    #[test]
    fn attack_with_self_and_another() {
        let s = bound_tree(
            "Legendary Creature",
            "Whenever you attack with Some Card and another legendary creature, draw a card.",
        );
        assert!(s.contains("AttacksWith { who: You, what: Objects { quant: SelfAndAtLeast { me: Objects { quant: SelfRef"), "{s}");
        assert!(s.contains("}, n: N(1) }"), "{s}");
        assert!(
            s.contains("alts: [[Supertype(\"legendary\"), Type(\"creature\")]]"),
            "{s}"
        );
        // Near miss: "another target creature" is a second target, no
        // filter of one set: the arm refuses it, and Lady Sun reads two
        // Moves through [return-both] instead of one untargeted set.
        let s = bound_tree(
            "Legendary Creature",
            "{T}: Return Some Card and another target creature to their owners' hands.",
        );
        assert!(!s.contains("SelfAndAtLeast"), "{s}");
        assert!(s.contains("Move"), "{s}");
        assert!(s.contains("Other"), "{s}");
    }

    /// Prismabasher: X counts permanents by their words alone, so the
    /// target count is fixed as the trigger goes on the stack and the
    /// +X/+X reads X again on resolution, one `Ability::Where`
    /// ([where-x-binds]).
    #[test]
    fn a_set_x_only_counts_lifts_the_where_over_targets() {
        let s = bound_tree(
            "Creature",
            "When this creature enters, up to X target creatures you control get +X/+X until end of turn, where X is the number of colors among permanents you control.",
        );
        assert!(
            s.starts_with("[Some(Where { x: NumberOfColors(ColorsOf(Objects { quant: Plural"),
            "{s}"
        );
        // Near miss: a set whose player is a target names that target
        // before the `Let` that binds it.
        let s = bound_tree(
            "Creature",
            "When this creature enters, up to X target creatures you control get +X/+X until end of turn, where X is the number of colors among permanents target opponent controls.",
        );
        assert!(
            s.starts_with("[Some(Let {") || s.starts_with("[Some(Triggered {"),
            "{s}"
        );
        assert!(s.contains("effect: [Where {"), "{s}");
    }

    /// Mitotic Manipulation, Armored Skyhunter: one permanent chosen where it
    /// is leaves no rest, so "the rest" is of the pick from the looked-at
    /// cards ([dig-pile], [the-other]).
    #[test]
    fn one_object_chosen_where_it_is_leaves_no_rest() {
        let s = bound_tree(
            "Sorcery",
            "Look at the top seven cards of your library. You may put one of those cards onto the battlefield if it has the same name as a permanent. Put the rest on the bottom of your library in any order.",
        );
        assert!(
            !s.contains("kind: Some(Permanent), posts: [], or: None } }], then"),
            "{s}"
        );
        assert!(s.contains("as_any_of: [Objects { quant: One"), "{s}");
        assert!(
            s.contains("Move { what: Objects { quant: Rest { of: 0 }"),
            "{s}"
        );
        // Near miss: several chosen where they are leave a rest (Balance).
        let s = bound_tree(
            "Sorcery",
            "Each player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest.",
        );
        assert!(
            s.contains("With { bind: [Objects { quant: NFromEach"),
            "{s}"
        );
        assert!(
            s.contains("Sacrifice { who: Each, what: Objects { quant: Rest { of: 0 }"),
            "{s}"
        );
    }

    /// There's Coffee in that Nebula: a permanent card is a card, so "from
    /// among them" after a list of cards holds of each kind.
    #[test]
    fn a_pool_after_a_permanent_card_holds_of_each_card() {
        let s = bound_tree(
            "Sorcery",
            "Look at the top five cards of your library. You may reveal a Plains card or nonland permanent card with mana value 3 or less from among them and put it into your hand. Put the rest on the bottom in a random order.",
        );
        assert!(s.contains("[[Subtype(\"plains\")]], kind: Some(Card), posts: [FromAmong(Objects { quant: Bound(0)"), "{s}");
        // Near miss: a permanent is no card, so the pool stays the last kind's.
        let s = bound_tree(
            "Sorcery",
            "Look at the top five cards of your library. You may reveal a Plains card or nonland permanent with mana value 3 or less from among them and put it into your hand. Put the rest on the bottom in a random order.",
        );
        assert!(
            s.contains("[[Subtype(\"plains\")]], kind: Some(Card), posts: [], or: Some("),
            "{s}"
        );
    }

    /// Preferred Selection: an `IfYouDont` happens only where its `IfYouDo`
    /// didn't, so its "one of those cards" is from the looked-at cards, never
    /// the card the `IfYouDo` put into the hand ([branch-binds]).
    #[test]
    fn a_cost_change_except_during_its_controllers_turn_is_for_spells_whose_controller_isnt_taking_the_turn(
    ) {
        let s = bound_tree(
            "Artifact",
            "Each spell costs {3} more to cast except during its controller's turn.",
        );
        assert!(
            s.contains("CostChange { what: Objects { quant: Each, filter: Filter { alts: [], kind: Some(Spell), posts: [NotDuringControllersTurn]"),
            "{s}"
        );
        // Near miss: with a "for each" the exception is not read.
        let s = bound_tree(
            "Artifact",
            "Each spell costs {1} more to cast for each creature you control except during its controller's turn.",
        );
        assert_eq!(s, "[None]");
        let s = bound_tree(
            "Artifact",
            "Each spell costs {1} more to cast for each creature you control.",
        );
        assert!(s.contains("CostChange"), "{s}");
    }

    /// Emergent Ultimatum: "the other cards" after an opponent chose one of
    /// them is what the choice left ([the-other]).
    #[test]
    fn the_other_cards_are_the_rest_of_the_choice() {
        let s = bound_tree(
            "Sorcery",
            "Search your library for up to three monocolored cards with different names and exile them. An opponent chooses one of those cards. Shuffle that card into your library. You may cast the other cards without paying their mana costs. Exile Some Card.",
        );
        assert!(
            s.contains("Performed { by: AnOpponent, effect: Choose("),
            "{s}"
        );
        assert!(
            s.contains(
                "May { who: You, then: [Cast { verb: Cast, what: Objects { quant: Rest { of: 0 }"
            ),
            "{s}"
        );
        // Near miss: "the other spells" is no rest of cards.
        let s = bound_tree(
            "Sorcery",
            "Exile the top three cards of your library. Choose one of them. You may cast the other spells this turn.",
        );
        assert_eq!(s, "[None]");
    }

    #[test]
    fn if_you_dont_never_names_what_if_you_do_introduced() {
        let s = bound_tree(
            "Enchantment",
            "At the beginning of your upkeep, look at the top two cards of your library. You may sacrifice this enchantment and pay {2}{G}{G}. If you do, put one of those cards into your hand. If you don't, put one of those cards on the bottom of your library.",
        );
        assert!(
            s.contains("IfYouDo([Move { what: Objects { quant: N(N(1))"),
            "{s}"
        );
        assert!(s.contains("IfYouDont([Move { what: Objects { quant: N(N(1)), filter: Filter { alts: [], kind: None, posts: [FromAmong(Objects { quant: Bound(0)"), "{s}");
        // Near miss: a sentence after the `IfYouDo` that is no alternative to
        // it names the card it put into the hand.
        let s = bound_tree(
            "Sorcery",
            "Look at the top two cards of your library. You may pay {2}. If you do, put one of those cards into your hand. Put that card on the bottom of your library.",
        );
        assert!(
            s.contains("IfYouDo([With { bind: [Objects { quant: N(N(1))"),
            "{s}"
        );
        assert!(s.contains("Move { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Card)"), "{s}");
    }

    /// Birthing Ritual: the card a `Where`'s X chooses is fixed inside it,
    /// so the rest said outside it is of the pile ([where-x-binds]).
    #[test]
    fn the_rest_outside_a_where_is_of_the_pile_its_x_chose_from() {
        let s = bound_tree("Enchantment", BIRTHING);
        assert!(
            s.contains("[Where { then: [Move { what: Objects { quant: One, filter: Filter { alts: [[Type(\"creature\")]], kind: Some(Card)"),
            "{s}"
        );
        assert!(
            s.contains("Move { what: Objects { quant: Rest { of: 1 }"),
            "{s}"
        );
        // Near miss: a rest inside the same `Where` is of the choice
        // (Emergent Woodwurm).
        let s = bound_tree(
            "Creature",
            "Whenever this creature attacks, look at the top X cards of your library, where X is its power. You may put a permanent card with mana value X or less from among them onto the battlefield. Put the rest on the bottom of your library in a random order.",
        );
        assert!(
            s.contains("Move { what: Objects { quant: Rest { of: 0 }"),
            "{s}"
        );
        assert!(
            s.contains(
                "Objects { quant: One, filter: Filter { alts: [], kind: Some(PermanentCard)"
            ),
            "{s}"
        );
    }

    /// Rotisserie Elemental: a branch that exiles X cards holds what is said
    /// of them after, inside its `Where` ([where-x-binds]).
    #[test]
    fn a_branch_exiling_x_cards_holds_what_is_said_of_them() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, put a skewer counter on this creature. Then you may sacrifice it. If you do, exile the top X cards of your library, where X is the number of skewer counters on this creature. You may play those cards this turn.",
        );
        assert!(
            s.contains("IfYouDo([Where { then: [With { bind: [Objects { quant: N(X)"),
            "{s}"
        );
        // Near miss: a play of nothing the branch exiled stays outside it.
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, put a skewer counter on this creature. Then you may sacrifice it. If you do, exile the top X cards of your library, where X is the number of skewer counters on this creature. You may play lands this turn.",
        );
        assert!(s.contains("}) }]), May { who: You, then: [Cast"), "{s}");
    }

    /// Silent-Blade Oni: "from among those cards" after a look at a hand is
    /// that hand ([from-revealed-hand]).
    #[test]
    fn those_cards_after_a_look_at_a_hand_are_the_hand() {
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, look at that player's hand. You may cast a spell from among those cards without paying its mana cost.",
        );
        assert!(s.contains("posts: [FromHand(That)]"), "{s}");
        // Near miss: a pile looked at after the hand is what "those cards"
        // names.
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, look at that player's hand. Then look at the top three cards of your library. You may cast a spell from among those cards without paying its mana cost.",
        );
        assert!(!s.contains("FromHand"), "{s}");
        assert!(s.contains("quant: Made"), "{s}");
    }

    /// Cloak and Dagger, Entwined: a target opponent and a target creature
    /// chosen in one clause, then one of two objects exiled until the
    /// source leaves ([choose-player-and-target], [exile-self-or-target]).
    #[test]
    fn a_target_opponent_and_a_target_creature_are_chosen_together() {
        let s = bound_tree(
            "Legendary Creature",
            "When Some Card enter, choose target opponent and up to one target creature they control. They reveal their hand. You may exile a nonland card from their hand or the chosen creature until Some Card leave the battlefield.",
        );
        assert!(
            s.contains(
                "effect: [Choose(TargetOpponent), Choose(Objects(Objects { quant: Introduced(0)"
            ),
            "{s}"
        );
        assert!(s.contains("posts: [Controller(That)]"), "{s}");
        assert!(
            s.contains("May { who: You, then: [Or([ExileUntilLeaves { what: Objects { quant: One"),
            "{s}"
        );
        assert!(
            s.contains("ExileUntilLeaves { what: Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: a creature chosen without "target" is no target chosen
        // with the player.
        let s = bound_tree(
            "Legendary Creature",
            "When Some Card enters, choose target opponent and a creature they control.",
        );
        assert!(!s.contains("Choose(TargetOpponent), Choose(Objects"), "{s}");
    }

    /// Lamplight Phoenix, Tidus: a keyword action after "and" is a step of
    /// the same option ([may-keyword-action]).
    #[test]
    fn a_keyword_action_joined_to_a_may_is_part_of_the_option() {
        let s = bound_tree(
            "Creature",
            "When this creature dies, you may exile it and collect evidence 4. If you do, return this card to the battlefield tapped.",
        );
        assert!(
            s.contains(
                "Action { by: None, name: \"collect evidence\", n: Some(N(4)) }] }, IfYouDo"
            ),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, you may draw a card and proliferate.",
        );
        assert!(
            s.contains("Draw { who: You, n: N(1) }, Action { by: None, name: \"proliferate\""),
            "{s}"
        );
        // Near misses: a keyword action said as its own sentence, and a
        // clause after "and" that is neither an imperative nor a keyword
        // action, stay outside the option.
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, you may draw a card. Proliferate.",
        );
        assert!(
            s.contains("Draw { who: You, n: N(1) }] }, Action { by: None, name: \"proliferate\""),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "Whenever this creature deals combat damage to a player, you may draw a card and each opponent loses 1 life.",
        );
        assert!(!s.contains("Draw { who: You, n: N(1) }, LoseLife"), "{s}");
    }

    /// Discordant Dirge: the hand a target player revealed or was looked at
    /// is that player's, not a second target ([from-revealed-hand]).
    #[test]
    fn from_a_target_players_hand_is_that_players() {
        let s = bound_tree(
            "Sorcery",
            "Look at target opponent's hand and choose up to two cards from it. That player discards those cards.",
        );
        assert!(s.contains("FromHand(That)"), "{s}");
        assert!(!s.contains("FromHand(TargetOpponent)"), "{s}");
        // Near miss: a hand its owner reveals is that player's own, not a
        // target's.
        let s = bound_tree(
            "Sorcery",
            "Reveal your hand. You may put a creature card from it onto the battlefield.",
        );
        assert!(s.contains("FromHand(You)"), "{s}");
    }

    /// Suffer the Past, Spoils of Evil: each clause of a leading "for each"
    /// that has an amount is one event of that many, and the rest loops
    /// alone ([for-each-is-the-amount]).
    #[test]
    fn each_counted_clause_of_a_leading_loop_is_one_event() {
        let s = bound_tree(
            "Sorcery",
            "Exile X target cards from target player's graveyard. For each card exiled this way, that player loses 1 life and you gain 1 life.",
        );
        assert!(!s.contains("ForEach"), "{s}");
        assert!(s.contains("LoseLife { who: That, n: CountOf("), "{s}");
        assert!(s.contains("GainLife { who: You, n: CountOf("), "{s}");
        let s = bound_tree(
            "Sorcery",
            "For each artifact or creature card in target opponent's graveyard, add {C} and you gain 1 life.",
        );
        assert!(s.contains("then: [AddMana("), "{s}");
        assert!(s.contains("GainLife { who: You, n: CountOf("), "{s}");
        // The one graveyard is the target's in the loop and that player's
        // in the gain ([target-opponent-choice]).
        assert_eq!(s.matches("TargetOpponent").count(), 1, "{s}");
        assert!(s.contains("In(Graveyard(That))"), "{s}");
        // Near miss: a second target said in the clause is its own.
        let s = bound_tree(
            "Sorcery",
            "For each creature card in your graveyard, add {C} and target opponent loses 1 life.",
        );
        assert!(s.contains("LoseLife { who: TargetOpponent"), "{s}");
        // Near miss: over players, "that player" is the pass's player, so
        // the loop stays.
        let s = bound_tree(
            "Sorcery",
            "For each opponent, that player loses 1 life and you gain 1 life.",
        );
        assert!(s.contains("ForEach { order: Leading"), "{s}");
        // Descendant of Masumaro: a removal "for each" is one removal.
        let s = bound_tree(
            "Creature",
            "At the beginning of your upkeep, remove a +1/+1 counter from this creature for each card in target opponent's hand.",
        );
        assert!(s.contains("RemoveCounters { n: CountOf("), "{s}");
    }

    /// Discordant Dirge, Stray from History: the chosen cards are bound
    /// where they are first said, after the look or reveal of the hand
    /// they come from, inside the `Where` or label ([binders],
    /// [from-revealed-hand]).
    #[test]
    fn a_chosen_card_is_bound_after_the_hand_it_comes_from() {
        let s = bound_tree(
            "Enchantment",
            "{B}, Sacrifice this enchantment: Look at target opponent's hand and choose up to X cards from it, where X is the number of verse counters on this enchantment. That player discards those cards.",
        );
        assert!(
            s.contains(
                "Where { then: [LookAtHand { who: You, whose: TargetOpponent }, With { bind"
            ),
            "{s}"
        );
        let s = bound_tree(
            "Sorcery",
            "Choose one —\n• Rewrite the Past — Return one or two target creature cards from your graveyard to your hand.\n• Repair the Timeline — Target opponent reveals their hand. You choose a nonland card from it. Exile that card.",
        );
        assert!(
            s.contains("then: [RevealHand(TargetOpponent), With { bind"),
            "{s}"
        );
        // Near miss: a token is said by nothing before it is made, so its
        // `With` still stands around the creation.
        let s = bound_tree(
            "Sorcery",
            "Create a 0/0 green and blue Fractal creature token. Put three +1/+1 counters on it.",
        );
        assert!(s.contains("[With { bind: [Objects { quant: Made"), "{s}");
        assert!(s.contains("then: [Create {"), "{s}");
    }

    /// Arm the Cathars: a plural "those creatures" after three targets is
    /// all three, and Don & Leo's "them" after an "exile X and Y" said as
    /// two exiles is both ([listed-objects]).
    #[test]
    fn those_creatures_after_targets_are_every_target() {
        let s = bound_tree(
            "Instant",
            "Until end of turn, target creature gets +3/+3, up to one other target creature gets +2/+2, and up to one other target creature gets +1/+1. Those creatures gain vigilance until end of turn.",
        );
        assert!(
            s.contains("Modify { what: Objects { quant: Bounds([Bound(2), Bound(1), Bound(0)])"),
            "{s}"
        );
        let s = bound_tree(
            "Creature",
            "At the beginning of your end step, exile up to one target artifact you control and up to one target creature you control. Then return them to the battlefield under their owners' control.",
        );
        assert!(s.contains("quant: Bounds([Bound(1), Bound(0)])"), "{s}");
        assert!(!s.contains("Unresolved"), "{s}");
        // Near miss: one target before "those creatures" is that target.
        let s = bound_tree(
            "Sorcery",
            "Target creature gets +2/+2 until end of turn. Those creatures gain trample until end of turn.",
        );
        assert!(
            s.contains("Modify { what: Objects { quant: Bound(0)"),
            "{s}"
        );
        assert!(!s.contains("Unresolved"), "{s}");
    }

    /// Revelation, Telepathy, Enduring Renewal: playing with hands revealed
    /// is each such player's own hand ([play-with-hand-revealed]).
    #[test]
    fn players_play_with_their_hands_revealed() {
        let s = bound_tree("Enchantment", "Players play with their hands revealed.");
        assert!(s.contains("Static([PlayWithHandRevealed(Each)])"), "{s}");
        let s = bound_tree(
            "Enchantment",
            "Your opponents play with their hands revealed.",
        );
        assert!(
            s.contains("Static([PlayWithHandRevealed(EachOpponent)])"),
            "{s}"
        );
        let s = bound_tree("Enchantment", "Play with your hand revealed.");
        assert!(s.contains("Static([PlayWithHandRevealed(You)])"), "{s}");
        // Near miss: only "revealed" is read.
        let s = bound_tree("Enchantment", "Players play with their hands hidden.");
        assert!(!s.contains("PlayWithHandRevealed"), "{s}");
    }

    /// Blood Feud: "another target creature" after "target creature" is
    /// other than that target ([other-target]).
    #[test]
    fn another_target_is_other_than_an_earlier_target() {
        let s = bound_tree("Sorcery", "Target creature fights another target creature.");
        assert!(
            s.contains("OtherTarget { n: N(1), up_to: false, than: EarlierTargets }"),
            "{s}"
        );
        // Near miss: an earlier land target can't be the creature, so
        // "another" is other than the source.
        let s = bound_tree(
            "Sorcery",
            "Destroy target land. Put a +1/+1 counter on another target creature.",
        );
        assert!(
            s.contains("OtherTarget { n: N(1), up_to: false, than: Source }"),
            "{s}"
        );
    }

    /// Heidegger, Shinra Executive: "opponents who control more creatures
    /// than you" is the plural of Oath of Druids' post
    /// ([controls-more-than]).
    #[test]
    fn opponents_who_control_more_than_you() {
        let s = bound_tree(
            "Creature",
            "At the beginning of your end step, create a number of 1/1 white Soldier creature tokens equal to the number of opponents who control more creatures than you.",
        );
        assert!(
            s.contains("kind: Some(Opponent), posts: [ControlsMoreThan { what: Filter { alts: [[Type(\"creature\")]]"),
            "{s}"
        );
        // Voice of Many: the mirror, "fewer".
        let s = bound_tree(
            "Creature",
            "When this creature enters, draw a card for each opponent who controls fewer creatures than you.",
        );
        assert!(
            s.contains("posts: [ControlsFewerThan { what: Filter { alts: [[Type(\"creature\")]]"),
            "{s}"
        );
        // Near miss: "less" is no comparison the post reads.
        let s = bound_tree(
            "Creature",
            "When this creature enters, draw a card for each opponent who controls less creatures than you.",
        );
        assert!(!s.contains("ControlsFewerThan"), "{s}");
        // Near miss: the comparison is with you or the player choosing.
        let s = bound_tree(
            "Creature",
            "At the beginning of your end step, create a number of 1/1 white Soldier creature tokens equal to the number of opponents who control more creatures than each other player.",
        );
        assert!(!s.contains("ControlsMoreThan"), "{s}");
    }

    /// Winding Constrictor: the replaced counters said in the passive are
    /// put again in the passive, of the replaced event's counters on its
    /// permanent ([backref]).
    #[test]
    fn those_kinds_of_counters_are_put_in_the_passive() {
        let s = bound_tree(
            "Creature",
            "If one or more counters would be put on an artifact or creature you control, that many plus one of each of those kinds of counters are put on that permanent instead.",
        );
        assert!(
            s.contains(
                "PutThose { by: Passive, n: Plus(ThatMany, 1), those: Objects { quant: Bound(1)"
            ),
            "{s}"
        );
        assert!(s.contains("on: Objects { quant: Bound(0)"), "{s}");
        // Near miss: what is put again must be the replaced counters.
        let s = bound_tree(
            "Creature",
            "If one or more counters would be put on an artifact or creature you control, that many plus one of those creatures are put on that permanent instead.",
        );
        assert!(!s.contains("PutThose"), "{s}");
    }

    /// Dreams of Steel and Oil: "the chosen cards" after two choices is
    /// both cards chosen ([marked-pool]).
    #[test]
    fn the_chosen_cards_are_every_card_chosen() {
        let s = bound_tree(
            "Sorcery",
            "Target opponent reveals their hand. You choose an artifact or creature card from it, then choose an artifact or creature card from their graveyard. Exile the chosen cards.",
        );
        assert!(
            s.contains("Exile(Objects { quant: Bounds([Bound(1), Bound(0)])"),
            "{s}"
        );
        // Near misses: the cards an opponent chose from a search are those
        // two, not every card found (Gifts Ungiven), and "the chosen card"
        // is one.
        let s = bound_tree(
            "Sorcery",
            "Search your library for up to four cards with different names and reveal them. Target opponent chooses two of those cards. Put the chosen cards into your graveyard and the rest into your hand. Then shuffle.",
        );
        assert!(!s.contains("Bounds("), "{s}");
        let s = bound_tree(
            "Sorcery",
            "Target opponent reveals their hand. You choose an artifact card from it, then choose a creature card from their graveyard. Exile the chosen card.",
        );
        assert!(s.contains("Exile(Objects { quant: Bound("), "{s}");
        assert!(!s.contains("Bounds("), "{s}");
    }

    /// Mirrorweave: "each other creature" in a spell is every creature but
    /// the target it copies, chosen first ([target-before-copy]).
    #[test]
    fn each_other_creature_copying_a_target_is_other_than_it() {
        let s = bound_tree(
            "Instant",
            "Each other creature becomes a copy of target nonlegendary creature until end of turn.",
        );
        assert!(
            s.contains("Spell([Choose(Objects(Objects { quant: Introduced(0)"),
            "{s}"
        );
        assert!(
            s.contains("alts: [[OtherThan(Objects { quant: Bound(0)"),
            "{s}"
        );
        assert!(s.contains("of: Objects { quant: Bound(0)"), "{s}");
        // Near miss: with no "other", nothing is excluded and the target
        // stays in place.
        let s = bound_tree(
            "Instant",
            "Each creature becomes a copy of target nonlegendary creature until end of turn.",
        );
        assert!(s.contains("BecomesCopy"), "{s}");
        assert!(!s.contains("Choose("), "{s}");
    }

    /// Angel of Serenity: "target creatures from the battlefield and/or
    /// creature cards from graveyards" is one target slot either kind may
    /// fill ([battlefield-or-graveyard]).
    #[test]
    fn a_target_from_the_battlefield_or_a_graveyard_is_one_slot() {
        let s = bound_tree(
            "Sorcery",
            "Exile up to three other target creatures from the battlefield and/or creature cards from graveyards.",
        );
        assert!(s.contains("posts: [In(Battlefield)], or: Some(Filter { alts: [[Type(\"creature\")]], kind: Some(Card), posts: [In(AGraveyard)]"), "{s}");
        // Near miss: a card from a hand is no graveyard card.
        let s = bound_tree(
            "Sorcery",
            "Exile up to one other target creature from the battlefield or creature card from your hand.",
        );
        assert!(!s.contains("or: Some("), "{s}");
    }

    /// Scarring Memories, Stupor: a target opponent continued by later verbs
    /// is the one target, chosen once, as a target player is
    /// ([continued-subject]).
    #[test]
    fn a_continued_target_opponent_is_targeted_once() {
        let s = bound_tree(
            "Sorcery",
            "Target opponent sacrifices a creature of their choice, discards a card, and loses 3 life.",
        );
        assert_eq!(s.matches("TargetOpponent").count(), 1, "{s}");
        assert!(s.contains("LoseLife { who: That, n: N(3) }"), "{s}");
        let s = bound_tree(
            "Sorcery",
            "Target opponent discards a card at random, then discards a card.",
        );
        assert_eq!(s.matches("TargetOpponent").count(), 1, "{s}");
        // Near miss: a second "target opponent" said again is a second
        // target.
        let s = bound_tree(
            "Sorcery",
            "Target opponent discards a card and target opponent loses 1 life.",
        );
        assert!(s.contains("LoseLife { who: TargetOpponent"), "{s}");
    }

    /// Invoke Despair: "repeat this process for" spells the instructions
    /// out again for each kind, with the target player that player
    /// ([repeat-process-for]).
    #[test]
    fn a_process_repeated_for_other_kinds_is_spelled_out() {
        let s = bound_tree(
            "Sorcery",
            "Target opponent sacrifices a creature of their choice. If they can't, they lose 2 life and you draw a card. Then repeat this process for an enchantment and a planeswalker.",
        );
        assert!(s.contains("Sacrifice { who: That, what: Objects { quant: One, filter: Filter { alts: [[Type(\"enchantment\")]]"), "{s}");
        assert!(s.contains("Sacrifice { who: That, what: Objects { quant: One, filter: Filter { alts: [[Type(\"planeswalker\")]]"), "{s}");
        assert_eq!(s.matches("TargetOpponent").count(), 1, "{s}");
        // Near miss: a described kind is no plain kind to swap in.
        let s = bound_tree(
            "Sorcery",
            "Target opponent sacrifices a creature of their choice. Then repeat this process for an enchantment that player controls.",
        );
        assert!(s.contains("[None]"), "{s}");
    }

    /// Rolling Hamsphere: what deals damage is one object, never the
    /// several tokens a creation made ([property-of-one]).
    #[test]
    fn a_damage_source_is_not_several_created_tokens() {
        let s = bound_tree(
            "Artifact — Vehicle",
            "Whenever this Vehicle attacks, create three 1/1 red Hamster creature tokens, then it deals X damage to any target, where X is the number of Hamsters you control.",
        );
        assert!(
            s.contains("Damage { source: Some(Objects { quant: SelfRef"),
            "{s}"
        );
        // Near miss: one token made is the "it" that deals.
        let s = bound_tree(
            "Artifact — Vehicle",
            "Whenever this Vehicle attacks, create a 1/1 red Hamster creature token, then it deals 1 damage to any target.",
        );
        assert!(
            s.contains("Damage { source: Some(Objects { quant: Bound(0)"),
            "{s}"
        );
    }

    /// Travel Through Caradhras: each vote's search finds its own land
    /// ([dig-per-pass]).
    #[test]
    fn a_counted_repeat_searches_in_each_pass() {
        let s = bound_tree(
            "Sorcery",
            "Council's dilemma — Starting with you, each player votes for Redhorn Pass or Mines of Moria. For each Redhorn Pass vote, search your library for a basic land card and put it onto the battlefield tapped. If you search your library this way, shuffle. For each Mines of Moria vote, return a card from your graveyard to your hand.",
        );
        assert!(
            s.contains("Repeat { times: Votes(\"redhorn pass\"), then: [With {"),
            "{s}"
        );
        // Near miss: a card chosen before the loop is copied in each pass,
        // not chosen again.
        let s = bound_tree(
            "Sorcery",
            "Exile the top ten cards of your library. Choose an instant or sorcery card exiled this way and copy it three times.",
        );
        assert!(!s.contains("then: [With"), "{s}");
        assert!(s.contains("Repeat"), "{s}");
    }

    /// Embermouth Sentinel: an "instead" that says the last instruction of
    /// a "may" again replaces that one inside it ([instead-last-of-may]).
    #[test]
    fn an_instead_replaces_the_last_instruction_of_a_may() {
        let s = bound_tree(
            "Creature",
            "When this creature enters, you may search your library for a basic land card, reveal it, then shuffle and put that card on top. If you control a Dragon, put that card onto the battlefield tapped instead.",
        );
        assert!(s.contains("to: OwnersLibraryTop, tapped: false, transformed: false, under: None, order: None }, Instead {"), "{s}");
        // Near miss: an "instead" with another verb than the last replaces
        // the whole option.
        let s = bound_tree(
            "Creature",
            "When this creature enters, you may draw a card, then discard a card. If you control a Dragon, draw two cards instead.",
        );
        assert!(s.contains("] }, Instead {"), "{s}");
    }

    /// Bogbrew Witch: "a card named A or B" is either name ([named-or]).
    #[test]
    fn a_card_named_one_or_another_is_either_name() {
        let s = bound_tree(
            "Creature",
            "{2}, {T}: Search your library for a card named Festering Newt or Bubbling Cauldron, put it onto the battlefield tapped, then shuffle.",
        );
        assert!(s.contains("posts: [NamedCard(\"Festering Newt\")], or: Some(Filter { alts: [], kind: Some(Card), posts: [NamedCard(\"Bubbling Cauldron\")]"), "{s}");
        // Near miss: a name of one word either side is one card's name.
        let s = bound_tree(
            "Creature",
            "{2}, {T}: Search your library for a card named Fact or Fiction, put it onto the battlefield tapped, then shuffle.",
        );
        assert!(s.contains("NamedCard(\"Fact or Fiction\")"), "{s}");
    }

    /// Monument to Perfection: "becomes …, loses all abilities, and gains
    /// …" in that order ([becomes-loses-gains]), its activation counted
    /// by distinct names ([different-names-among]), and "a basic, Sphere,
    /// or Locus land card" a land of each ([subtypes-before-type]).
    #[test]
    fn monument_to_perfection_reads_whole() {
        let s = bound_tree(
            "Artifact",
            "{3}: This artifact becomes a 9/9 Phyrexian Construct artifact creature, loses all abilities, and gains indestructible and toxic 9. Activate only if there are nine or more lands with different names among the basic, Sphere, and Locus lands you control.",
        );
        assert!(s.contains("Loses { what: Objects { quant: SelfRef"), "{s}");
        assert!(s.contains("Modify { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: None, gains: [Keyword { name: \"indestructible\""), "{s}");
        assert!(
            s.contains("DifferentNamesAmong(Objects { quant: Plural"),
            "{s}"
        );
        assert!(s.contains("[Subtype(\"sphere\"), Type(\"land\")]"), "{s}");
        // Near misses: losing counters is no loss of abilities; a noun the
        // set does not end in is no count of its names; a list with no
        // card type after it gives none to its subtypes.
        let s = bound_tree(
            "Creature",
            "{3}: This creature becomes a 1/1 Human, loses all counters, and gains hexproof.",
        );
        assert!(!s.contains("Loses {"), "{s}");
        let s = bound_tree(
            "Artifact",
            "{3}: Draw a card. Activate only if there are nine or more creatures with different names among the basic, Sphere, and Locus lands you control.",
        );
        assert!(!s.contains("DifferentNamesAmong"), "{s}");
        let s = bound_tree(
            "Artifact",
            "{3}, {T}: Search your library for a basic, Sphere, or Locus card, reveal it, put it into your hand, then shuffle.",
        );
        assert!(!s.contains("[Subtype(\"sphere\"), Type(\"land\")]"), "{s}");
    }

    /// Kitesail Larcenist: "the chosen permanents become Treasure
    /// artifacts with "…" and lose all other abilities"
    /// ([becomes-with-loses], [reference-number]).
    #[test]
    fn chosen_permanents_become_treasures_with_an_ability() {
        let s = bound_tree(
            "Creature",
            "When this creature enters, for each player, choose up to one other target artifact or creature that player controls. For as long as this creature remains on the battlefield, the chosen permanents become Treasure artifacts with \"{T}, Sacrifice this artifact: Add one mana of any color\" and lose all other abilities.",
        );
        assert!(
            s.contains("types: [Subtype(\"treasure\"), Type(\"artifact\")]"),
            "{s}"
        );
        assert!(s.contains("GrantAbility"), "{s}");
        assert!(
            s.contains("lost: [All { other: true, of: Abilities }]"),
            "{s}"
        );
        // Near miss: a bare "they" says no noun, so no number, and stays
        // unread here.
        let s = bound_tree(
            "Creature",
            "When this creature enters, for each player, choose up to one other target artifact or creature that player controls. For as long as this creature remains on the battlefield, they become Treasure artifacts with \"{T}, Sacrifice this artifact: Add one mana of any color\" and lose all other abilities.",
        );
        assert!(!s.contains("GrantAbility"), "{s}");
    }

    /// Brudiclad, Telchor Engineer: "each other token" after a choice you
    /// may make is other than the chosen token ([other-than-named-before]),
    /// and "that token" in what they become a copy of is the chosen one,
    /// never the copying tokens themselves ([copy-of-not-itself]).
    #[test]
    fn each_other_token_becomes_a_copy_of_the_one_you_may_choose() {
        let tree = |type_line: &str, text: &str| {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Legendary Artifact Creature — Phyrexian Artificer",
            "At the beginning of combat on your turn, create a 2/1 blue Phyrexian Myr artifact creature token. Then you may choose a token you control. If you do, each other token you control becomes a copy of that token.",
        );
        assert!(
            s.contains("BecomesCopy { what: Objects { quant: Each, filter: Filter { alts: [[OtherThan(Objects { quant: Bound(0)")
                && s.contains("of: Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Token)"),
            "{s}"
        );
        // Near miss: a color you may choose is no object, so "each other"
        // after it stays other than this permanent.
        let s = tree(
            "Creature — Shapeshifter",
            "At the beginning of combat on your turn, you may choose a color. If you do, each other creature you control gains protection from the chosen color until end of turn.",
        );
        assert!(s.contains("Triggered") && !s.contains("OtherThan("), "{s}");
    }

    /// Aang's Journey: "those cards" after an "instead" search that finds
    /// two cards is whichever search was done, the one land or the land
    /// and the Shrine ([instead-either-object]).
    #[test]
    fn those_cards_after_an_instead_that_finds_two_are_either_search() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Search your library for a basic land card. If this spell was kicked, instead search your library for a basic land card and a Shrine card. Reveal those cards, put them into your hand, then shuffle.",
        );
        assert!(
            s.contains(
                "Reveal { who: You, what: Objects { quant: Bounds([Bound(2), Bound(1), Bound(0)])"
            ),
            "{s}"
        );
        // Near miss: what the replacement does with another verb is no
        // card it found.
        let s = tree(
            "Search your library for a basic land card. If this spell was kicked, instead exile a card from your graveyard and search your library for a basic land card. Reveal those cards, put them into your hand, then shuffle.",
        );
        assert!(
            s.contains("Spell(") && !s.contains("Bounds([Bound(2), Bound(1), Bound(0)])"),
            "{s}"
        );
    }

    /// Hazel of the Rootbloom: what the effect "instead" replaces would have
    /// made never exists, so "that token" inside the `Instead` is the
    /// target, not the copy that was never created ([instead-never-made]).
    #[test]
    fn inside_an_instead_the_replaced_effects_result_is_never_named() {
        let tree = |type_line: &str, text: &str| {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Legendary Creature — Squirrel Druid",
            "At the beginning of your end step, create a token that's a copy of target token you control. If that token is a Squirrel, instead create two tokens that are copies of it.",
        );
        assert!(
            s.contains("Let { bind: [Objects { quant: Target") && !s.contains("quant: Made"),
            "{s}"
        );
        // Near miss: a choice made again by another player instead names
        // what the replaced choice chose (Mythos of Snapdax).
        let s = tree(
            "Sorcery",
            "Each player chooses an artifact, a creature, an enchantment, and a planeswalker from among the nonland permanents they control, then sacrifices the rest. If {B}{R} was spent to cast this spell, you choose the permanents for each player instead.",
        );
        assert!(s.contains("bind: [Objects { quant: Made, filter: Filter { alts: [], kind: None, posts: [], or: None } }], then"), "{s}");
    }

    /// Slaughter the Strong: each player's own any number of creatures, each
    /// with their own total power of 4, not one set for the whole table.
    #[test]
    fn each_players_any_number_binds_any_number_from_each() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Each player chooses any number of creatures they control with total power 4 or less, then sacrifices all other creatures they control.",
        );
        assert!(s.contains("quant: AnyNumberFromEach"), "{s}");
        // Near miss: one player's choice is one set.
        let s = tree(
            "You choose any number of creatures you control with total power 4 or less, then sacrifice all other creatures you control.",
        );
        assert!(
            s.contains("quant: AnyNumber") && !s.contains("AnyNumberFromEach"),
            "{s}"
        );
    }

    /// [n-from-each]: "up to two" from each player's own search is up to
    /// two from each library, not two for the whole table. A search by
    /// one player in a sentence that also says "each player" stays `UpTo`.
    #[test]
    fn each_players_up_to_search_binds_up_to_from_each() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "When this creature dies, each player may search their library for up to two basic land cards, put them onto the battlefield, then shuffle.",
        );
        assert!(s.contains("quant: UpToFromEach(N(2))"), "{s}");
        let s = tree(
            "When this creature dies, each player draws a card. You may search your library for up to two basic land cards, put them onto the battlefield, then shuffle.",
        );
        assert!(
            s.contains("quant: UpTo(N(2))") && !s.contains("UpToFromEach"),
            "{s}"
        );
    }

    /// [search-by-names]: "for each creature, you may search for a card with
    /// the same name as that creature" is one search for a card named as
    /// each (Clarion Ultimatum's ruling), not a search per creature, and the
    /// sentence after it is outside the "may": you shuffle either way. "Up
    /// to two cards with the same name as that creature" is no card per
    /// creature, so it stays a loop.
    #[test]
    fn a_card_named_as_each_is_one_search() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "For each creature you control, you may search your library for a creature card with the same name as that creature. Put those cards onto the battlefield, then shuffle.",
        );
        assert!(s.contains("quant: OneNamedAsEach("), "{s}");
        assert!(!s.contains("ForEach") && !s.contains("SameNameAs"), "{s}");
        assert!(s.contains("and: [] }] }, Move {"), "{s}");
        let s = tree(
            "For each creature you control, you may search your library for up to two creature cards with the same name as that creature. Put those cards onto the battlefield, then shuffle.",
        );
        assert!(
            s.contains("ForEach") && !s.contains("OneNamedAsEach"),
            "{s}"
        );
    }

    /// [change-a-target]: "change a target of" is one of the spell's
    /// targets (CR 115.7b); "change the target of" stays all or none.
    #[test]
    fn a_target_changed_is_one_of_them() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Artifact Creature",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree("{U}: Change a target of target spell or ability to this creature.");
        assert!(s.contains("ChangeATargetTo {"), "{s}");
        let s = tree("{U}: Change the target of target spell or ability to this creature.");
        assert!(
            s.contains("ChangeTargetTo {") && !s.contains("ChangeATargetTo"),
            "{s}"
        );
    }

    /// [cast-additional]: "each player who has cast a nonartifact spell
    /// this turn can't cast additional nonartifact spells" is one such
    /// spell each turn; a second filter that differs is no such rule.
    #[test]
    fn cast_additional_is_no_more_than_one() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Artifact Creature",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree("Each player who has cast a nonartifact spell this turn can't cast additional nonartifact spells.");
        assert!(
            s.contains(
                "CantCastMoreThanEachTurn { n: 1, what: Filter { alts: [[Non(\"artifact\")]]"
            ),
            "{s}"
        );
        let s = tree("Each player who has cast a nonartifact spell this turn can't cast additional artifact spells.");
        assert!(!s.contains("CantCastMoreThanEachTurn"), "{s}");
    }

    /// [damage-as-though-had]: "all damage is dealt to you as though its
    /// source had infect" is a rule about damage, to you only; "all damage
    /// is dealt to you" alone says no keyword and is no such rule.
    #[test]
    fn damage_dealt_as_though_its_source_had_a_keyword() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Enchantment",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree("All damage is dealt to you as though its source had infect.");
        assert!(
            s.contains(
                "DamageAsThoughSourceHad { to: Some(You), keyword: Keyword { name: \"infect\""
            ),
            "{s}"
        );
        let s = tree("All damage is dealt as though its source had wither.");
        assert!(s.contains("DamageAsThoughSourceHad { to: None"), "{s}");
        let s = tree("All damage is dealt as though its source had.");
        assert!(!s.contains("DamageAsThoughSourceHad"), "{s}");
    }

    /// [already-control]: "each Angel you already control" is the Angels
    /// you control; another player "already controls" is not read.
    #[test]
    fn already_control_is_control() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let a = tree("Each other Angel you control enters with an additional +1/+1 counter on it for each Angel you already control.");
        let b = tree("Each other Angel you control enters with an additional +1/+1 counter on it for each Angel you control.");
        assert!(a.contains("Some(") && a == b, "{a}\n{b}");
        let s = tree("Each other Angel you control enters with an additional +1/+1 counter on it for each Angel your opponents already control.");
        assert!(!s.contains("Some("), "{s}");
    }

    /// [controller-said-again]: "Those players" says the exiled creatures
    /// again only to name their controllers, so "those cards" is what each
    /// pass searched for ([pass-pile]). A description said again outside a
    /// controller still introduces: Nettling Curse's two "enchanted
    /// creature" events are both what "its controller" may mean.
    #[test]
    fn a_controller_said_again_introduces_nothing() {
        let tree = |type_line: &str, text: &str| {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Sorcery",
            "Exile target creature you don't control. For each creature exiled this way, its controller searches their library for a basic land card. Those players put those cards onto the battlefield tapped, then shuffle.",
        );
        assert!(s.contains("With { bind: [Objects { quant: Made"), "{s}");
        let s = tree(
            "Enchantment — Aura Curse",
            "Whenever enchanted creature attacks or blocks, its controller loses 3 life.",
        );
        assert!(s.contains("quant: Bounds([Bound(1), Bound(0)])"), "{s}");
    }

    /// [instead-either-object]: after "instead search …", "those cards"
    /// is whichever search was done. Near miss keeping one binder: a
    /// target "instead" chooses (Expel the Unworthy). A replacement that
    /// finds two objects (Aang's Journey) has its own test since b75.
    #[test]
    fn a_reference_after_instead_is_whichever_was_done() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Search your library for up to two basic Forest cards. If you control a Nissa planeswalker, instead search your library for up to three land cards. Reveal those cards, put them into your hand, then shuffle.",
        );
        assert!(s.contains("quant: Bounds([Bound(1), Bound(0)])"), "{s}");
        let s = tree(
            "Choose target creature with mana value 3 or less. If this spell was kicked, instead choose target creature. Exile the chosen creature, then its controller gains life equal to its mana value.",
        );
        assert!(!s.contains("Bounds("), "{s}");
        // "Two of them" picks from whichever look was done (Farsight
        // Ritual); a replacement by another verb is no alternative look.
        let s = tree(
            "Look at the top four cards of your library. If this spell was kicked, look at the top eight cards of your library instead. Put two of them into your hand and the rest on the bottom of your library in a random order.",
        );
        assert!(
            s.contains("FromAmong(Objects { quant: Bounds([Bound(1), Bound(0)])"),
            "{s}"
        );
        let s = tree(
            "Look at the top four cards of your library. If this spell was kicked, reveal the top eight cards of your library instead. Put two of them into your hand and the rest on the bottom of your library in a random order.",
        );
        assert!(!s.contains("Bounds("), "{s}");
    }

    /// [enters-tapped-and-attacking]: "Ragavan enters tapped and
    /// attacking" after creating Ragavan is the token created tapped and
    /// attacking. A sentence naming something else does not fold in.
    #[test]
    fn a_created_token_that_enters_tapped_and_attacking() {
        let face = |text| Face {
            name: "Some Card",
            type_line: "Legendary Creature — Human Pirate",
            text,
        };
        let lines = read_face(
            &face("Whenever Some Card attacks, create Ragavan, a legendary 2/1 red Monkey creature token. Ragavan enters tapped and attacking. Exile that token at end of combat."),
            "Some Card",
        );
        let s = format!("{:?}", lines[0].parsed.as_ref().ok());
        assert!(
            s.contains("tapped: true") && s.contains("attacking: Some(ControllerChooses)"),
            "{s}"
        );
        let lines = read_face(
            &face("Whenever Some Card attacks, create Ragavan, a legendary 2/1 red Monkey creature token. Kari enters tapped and attacking. Exile that token at end of combat."),
            "Some Card",
        );
        let s = format!("{:?}", lines[0].parsed.as_ref().ok());
        assert!(!s.contains("attacking: Some"), "{s}");
    }

    /// [exactly], [trailing-if-not-all]: "if its power is exactly 20" is
    /// "is 20", and after "destroy all other creatures" the "its" of a
    /// one-shot "if" is the card, not each creature in turn. A static's
    /// "each … if it …" is still each in turn (Pollywog Symbiote).
    #[test]
    fn exactly_twenty_and_its_after_all() {
        let tree = |type_line: &str, text: &str| {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Legendary Creature — Human Scout",
            "Whenever you gain life, Some Card explores. Then destroy all other creatures if its power is exactly 20.",
        );
        assert!(
            s.contains("PowerOf(Objects { quant: SelfRef") && s.contains("op: Eq, value: N(20)"),
            "{s}"
        );
        let s = tree(
            "Creature — Frog",
            "Each creature spell you cast costs {1} less to cast if it has mutate.",
        );
        assert!(s.contains("quant: Itself"), "{s}");
    }

    /// [n-from-each]: "Each player chooses five lands they control and
    /// sacrifices the rest" keeps five of each player's lands, not five
    /// across the table. One player's "chooses five … the rest" stays `N`.
    #[test]
    fn each_players_exact_choice_binds_n_from_each() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Enchantment",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "When this enchantment enters, each player chooses five lands they control and sacrifices the rest.",
        );
        assert!(s.contains("quant: NFromEach(N(5))"), "{s}");
        let s = tree(
            "When this enchantment enters, target player chooses five lands they control and sacrifices the rest.",
        );
        assert!(
            s.contains("quant: N(N(5))") && !s.contains("NFromEach"),
            "{s}"
        );
    }

    /// [dig-per-pass] through a leading "If": Ultimate Magic: Meteor
    /// chooses one permanent for each opponent, not one for them all. A
    /// choice under the same "If" with no loop stays one binder.
    #[test]
    fn a_loop_under_an_if_binds_in_each_pass() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "If this spell was cast from exile, for each opponent, choose an artifact or land that player controls. Destroy the chosen permanents.",
        );
        assert!(
            s.contains("then: [Choose(Objects(Objects { quant: One") && s.contains("quant: Made"),
            "{s}"
        );
        let s = tree(
            "If this spell was cast from exile, choose an artifact or land an opponent controls. Destroy the chosen permanent.",
        );
        assert!(!s.contains("quant: Made") && !s.contains("ForEach"), "{s}");
    }

    /// [exile-self-or-target]: Kaya, Ghost Assassin exiles itself or the
    /// creature it targeted, chosen as the ability resolves, and "that
    /// card" is whichever. Not "~ or a creature you control", no target.
    #[test]
    fn exile_this_or_a_target_is_a_choice_of_the_two() {
        let tree = |text: &str| {
            let face = Face {
                name: "Kaya, Ghost Assassin",
                type_line: "Legendary Planeswalker — Kaya",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Kaya, Ghost Assassin")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "0: Exile Kaya, Ghost Assassin or up to one target creature. Return that card to the battlefield under its owner's control at the beginning of your next upkeep. You lose 2 life.",
        );
        assert!(s.contains("Or([Exile(Objects { quant: SelfRef"), "{s}");
        assert!(s.contains("Bounds("), "{s}");
        let s = tree("0: Exile Kaya, Ghost Assassin or a creature you control.");
        assert!(!s.contains("Or([Exile("), "{s}");
    }

    /// [not-marked-this-way]: "the exiled cards not cast this way" is
    /// "that weren't cast this way". Without "this way" it says nothing
    /// of this ability's casting and is not read so.
    #[test]
    fn not_cast_this_way_is_that_werent_cast_this_way() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Exile the top six cards of your library. You may cast up to two sorcery spells with mana value 3 or less from among them without paying their mana costs. Put the exiled cards not cast this way on the bottom of your library in a random order.",
        );
        assert!(s.contains("Not(Marked(Cast))"), "{s}");
        let s = tree(
            "Exile the top six cards of your library. Put the exiled cards not cast on the bottom of your library in a random order.",
        );
        assert!(!s.contains("Not(Marked(Cast))"), "{s}");
    }

    /// [instead-either-object]'s "the rest": after an `Instead` whose
    /// choice replaced the one before it, the rest is of whichever was
    /// made (Consult the Star Charts). Not Flow State's own "and the rest"
    /// inside the `Instead`, which is its own choice's.
    #[test]
    fn the_rest_after_an_instead_is_of_whichever_choice_was_made() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Instant",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Look at the top X cards of your library, where X is the number of lands you control. Put one of those cards into your hand. If this spell was kicked, put two of those cards into your hand instead. Put the rest on the bottom of your library in a random order.",
        );
        assert!(
            s.contains("quant: RestOfEither([Bound(1), Bound(0)])"),
            "{s}"
        );
        let s = tree(
            "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order. If there is an instant card and a sorcery card in your graveyard, instead put two of them into your hand and the rest on the bottom of your library in any order.",
        );
        assert!(!s.contains("RestOfEither"), "{s}");
        assert_eq!(s.matches("quant: Rest { of: 0 }").count(), 2, "{s}");
    }

    /// [instead-restates]: an `Instead` that says every instruction of the
    /// `With` it ends again replaces that `With` whole, so it stands after
    /// it (Flow State, Grow from the Ashes). One that says another verb
    /// ("exile the rest") does not restate the sentence and stays.
    #[test]
    fn an_instead_that_restates_the_sentence_replaces_all_of_it() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Search your library for a basic land card, put it onto the battlefield, then shuffle. If this spell was kicked, instead search your library for two basic land cards, put them onto the battlefield, then shuffle.",
        );
        assert!(
            s.contains("Shuffle(You)] }, Instead { cond: WasKicked, then: [With {"),
            "{s}"
        );
        let s = tree(
            "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order. If you control a Wizard, instead put two of them into your hand and exile the rest.",
        );
        assert!(s.contains("Instead {"), "{s}");
        assert!(!s.contains("Some(Any) }] }, Instead {"), "{s}");
    }

    /// [pass-pile] over card types: Atraxa, Grand Unifier puts one card
    /// of each type into your hand, and "the rest" is the revealed cards
    /// less every pass's card: the pile says the pool it was chosen from.
    /// A "the rest" with no loop keeps its one choice's rest.
    #[test]
    fn a_card_per_card_type_is_chosen_in_each_pass() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Reveal the top ten cards of your library. For each card type, you may put a card of that type from among the revealed cards into your hand. Put the rest on the bottom of your library in a random order.",
        );
        assert!(
            s.contains("quant: Made, filter: Filter { alts: [], kind: None, posts: [FromAmong(")
                && s.contains(
                    "ForEachCardType([May { who: You, then: [Move { what: Objects { quant: One"
                )
                && s.contains("quant: Rest { of: 0 }"),
            "{s}"
        );
        let s = tree(
            "Reveal the top ten cards of your library. You may put a card from among the revealed cards into your hand. Put the rest on the bottom of your library in a random order.",
        );
        assert!(
            s.contains("quant: Rest")
                && !s.contains(
                    "quant: Made, filter: Filter { alts: [], kind: None, posts: [FromAmong("
                ),
            "{s}"
        );
    }

    /// Lightning Storm's "You may choose a new target for it" is the
    /// spell's new targets, as many as it has; "a new target" without
    /// "for" names no spell, and is no `ChooseNewTargets`.
    #[test]
    fn a_new_target_for_a_spell_chooses_its_new_targets() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Instant",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Discard a land card: Put two charge counters on this card. You may choose a new target for it. Any player may activate this ability but only if this card is on the stack.",
        );
        assert!(
            s.contains("ChooseNewTargets(Objects { quant: SelfRef"),
            "{s}"
        );
        let s = tree("You may choose a new target creature you control.");
        assert!(!s.contains("ChooseNewTargets"), "{s}");
    }

    /// [pass-target]: Mass Mutiny's "for each opponent, gain control of up
    /// to one target creature that player controls" is a target per
    /// opponent, bound in the pass, and "those creatures" after the loop is
    /// what every pass targeted. A target whose words don't say the pass's
    /// player, or that says "that player" with no loop over players, is
    /// bound once in the `Let`.
    #[test]
    fn a_target_that_says_the_pass_is_bound_in_each_pass() {
        let tree = |type_line: &str, text: &str| {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Sorcery",
            "For each opponent, gain control of up to one target creature that player controls until end of turn. Untap those creatures. They gain haste until end of turn.",
        );
        assert!(
            s.contains("then: [GainControl { what: Objects { quant: Target")
                && s.contains("quant: Made")
                && !s.contains("Let {"),
            "{s}"
        );
        let s = tree(
            "Sorcery",
            "For each opponent, target creature you control deals 1 damage to that player. Untap that creature.",
        );
        assert!(
            s.contains("Some(Let {") && !s.contains("quant: Made"),
            "{s}"
        );
        let s = tree(
            "Creature",
            "Whenever an opponent casts a spell, tap up to one target creature that player controls. Put a stun counter on it.",
        );
        assert!(s.contains("Some(Let {") && !s.contains("With {"), "{s}");
    }

    /// [pass-reflexive]: Nihiloor's "When you do" after "for each
    /// opponent, tap up to one …" triggers for each creature tapped, so it
    /// goes into the pass with its tapped creature. One that names nothing
    /// the pass chose stays after the loop.
    #[test]
    fn a_when_you_do_after_a_loop_answers_each_pass() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "When this creature enters, for each opponent, tap up to one untapped creature you control. When you do, gain control of target creature that player controls with power less than or equal to the tapped creature's power for as long as you control this creature.",
        );
        assert!(s.contains("or: None } }), WhenYouDo("), "{s}");
        let s = tree(
            "When this creature enters, for each opponent, tap up to one untapped creature you control. When you do, you gain 2 life.",
        );
        assert!(s.contains("})] }, WhenYouDo([GainLife"), "{s}");
    }

    /// [article-said-once]: "deals damage to an opponent or battle" is one
    /// recipient of either kind, "an" said once for both. "Each opponent
    /// or battle" is no such pair.
    #[test]
    fn an_opponent_or_battle_is_one_recipient() {
        let tree = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let s = tree(
            "Whenever an instant or sorcery spell you control deals damage to an opponent or battle, you gain 2 life.",
        );
        assert!(
            s.contains("to: [Or([Player(AnOpponent), Objects(Objects { quant: One, filter: Filter { alts: [[Type(\"battle\")]]"),
            "{s}"
        );
        let s = tree(
            "Whenever an instant or sorcery spell you control deals damage to each opponent or battle, you gain 2 life.",
        );
        assert!(!s.contains("Or([Player(EachOpponent)"), "{s}");
    }

    /// [different-values-among]
    #[test]
    fn the_number_of_different_mana_values_among() {
        let s = format!(
            "{:?}",
            read(
                "Creature — Elemental",
                "Whenever you discard a card, target creature an opponent controls gets -X/-0 until your next turn, where X is the number of different mana values among cards in your graveyard."
            )
        );
        assert!(s.contains("DifferentValuesAmong { stat: ManaValue"), "{s}");
    }

    /// The near miss: "different mana values of" is no count among them.
    #[test]
    fn the_number_of_different_mana_values_of_is_not_read() {
        let face = Face {
            name: "Some Card",
            type_line: "Creature — Elemental",
            text: "Whenever you discard a card, target creature an opponent controls gets -X/-0 until your next turn, where X is the number of different mana values of cards in your graveyard.",
        };
        let s = format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("DifferentValuesAmong"), "{s}");
    }

    /// The near miss: one player's sacrifice binds one creature.
    #[test]
    fn one_players_sacrifice_binds_one() {
        let face = Face {
            name: "Some Card",
            type_line: "Instant",
            text: "Target player sacrifices a creature of their choice. You gain life equal to that creature's toughness.",
        };
        let s = format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(s.contains("With { bind: [Objects { quant: One"), "{s}");
        assert!(!s.contains("NFromEach"), "{s}");
    }

    #[test]
    fn spend_only_mana_produced_by_creatures_to_cast_this_spell() {
        let s = format!(
            "{:?}",
            read(
                "Artifact Creature — Myr",
                "Spend only mana produced by creatures to cast this spell."
            )
        );
        assert!(s.contains("CastSpending(ProducedBy("), "{s}");
        let s = format!(
            "{:?}",
            read(
                "Creature — Zombie Avatar",
                "You can't spend mana to cast this spell."
            )
        );
        assert!(s.contains("CastSpending(None)"), "{s}");
    }

    #[test]
    fn spend_only_mana_produced_by_creatures_on_other_spells_is_not_this_spell() {
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "Spend only mana produced by creatures to cast creature spells.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("CastSpending"), "{s}");
    }

    #[test]
    fn gains_said_after_what_the_becomes_keeps() {
        let s = format!(
            "{:?}",
            read(
                "Creature — Human Dragon",
                "Whenever a Dragon you control enters, put a +1/+1 counter on this creature. Until end of turn, this creature becomes a Dragon in addition to his other types and gains flying."
            )
        );
        assert!(
            s.contains("keeps: OtherTypes") && s.contains("gains: [Keyword { name: \"flying\""),
            "{s}"
        );
    }

    #[test]
    fn they_become_and_gain_after_the_keeps_is_not_read() {
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Gain control of up to two target creatures until end of turn. Untap those creatures. Until end of turn, they become Warriors in addition to their other types and gain haste.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("name: \"haste\""), "{s}");
    }

    #[test]
    fn counters_cant_be_put_on_a_group() {
        let s = format!(
            "{:?}",
            read(
                "Enchantment",
                "Counters can't be put on artifacts, creatures, enchantments, or lands."
            )
        );
        assert!(s.contains("rule: CantHaveCountersPut"), "{s}");
    }

    #[test]
    fn counters_cant_be_put_on_one_object_is_not_read() {
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "Counters can't be put on target creature.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("CantHaveCountersPut"), "{s}");
    }

    #[test]
    fn a_group_said_once_names_its_target_player_once() {
        let s = format!(
            "{:?}",
            read(
                "Instant",
                "Until end of turn, each creature target player controls loses all abilities and becomes a blue Frog with base power and toughness 1/1."
            )
        );
        assert_eq!(
            (
                s.matches("Controller(Target)").count(),
                s.matches("Controller(That)").count()
            ),
            (1, 1),
            "{s}"
        );
    }

    #[test]
    fn a_player_cant_block_with_a_group_it_controls() {
        let s = format!(
            "{:?}",
            read(
                "Creature — Eldrazi",
                "Your opponents can't block with creatures with even mana values."
            )
        );
        assert!(
            s.contains("Controller(EachOpponent)") && s.contains("rule: CantBlock"),
            "{s}"
        );
    }

    #[test]
    fn cant_block_with_one_creature_is_not_read() {
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "Your opponents can't block with this creature.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("CantBlock"), "{s}");
    }
    fn trees_of(type_line: &str, text: &str) -> String {
        format!(
            "{:?}",
            read_face(
                &Face {
                    name: "Some Card",
                    type_line,
                    text
                },
                "Some Card"
            )
            .iter()
            .map(|l| l.parsed.as_ref().ok())
            .collect::<Vec<_>>()
        )
    }

    #[test]
    fn a_kicked_spell_is_a_state_of_the_spell() {
        let s = trees_of(
            "Creature — Lizard",
            "Whenever you cast a kicked spell, put a +1/+1 counter on this creature.",
        );
        assert!(
            s.contains("alts: [[State(Kicked)]], kind: Some(Spell)"),
            "{s}"
        );
        let s = trees_of(
            "Legendary Creature — Zombie Knight",
            "When Some Card enters, if he was kicked, create eight 2/2 black Zombie Knight creature tokens with menace.",
        );
        assert!(
            s.contains("WasKicked") && !s.contains("State(Kicked)"),
            "{s}"
        );
        // Near miss: "kicker" is not "kicked".
        let s = trees_of(
            "Creature — Lizard",
            "Whenever you cast a kicker spell, put a +1/+1 counter on this creature.",
        );
        assert!(!s.contains("Kicked"), "{s}");
    }

    #[test]
    fn another_player_with_no_cards_in_hand() {
        let s = trees_of(
            "Artifact",
            "At the beginning of each player's upkeep, if that player has no cards in hand, that player draws three cards.",
        );
        assert!(
            s.contains("PlayerHas { who: That, op: Le, n: 0, what: CardsInHand }"),
            "{s}"
        );
        // Near miss: another zone with "has no cards" is not this arm.
        let s = trees_of(
            "Artifact",
            "At the beginning of each player's upkeep, if that player has no cards in their graveyard, that player draws three cards.",
        );
        assert!(!s.contains("at_most: 0, what: CardsInHand"), "{s}");
    }

    #[test]
    fn tribute_not_paid_is_its_own_condition() {
        let s = trees_of(
            "Creature — Snake",
            "When this creature enters, if tribute wasn't paid, you gain 4 life.",
        );
        assert!(s.contains("TributeNotPaid), effect: [GainLife"), "{s}");
        // Near miss: "was paid" is not the rule's condition.
        let s = trees_of(
            "Creature — Snake",
            "When this creature enters, if tribute was paid, you gain 4 life.",
        );
        assert!(!s.contains("Tribute"), "{s}");
    }

    #[test]
    fn day_and_night_are_the_games() {
        let s = trees_of(
            "Creature — Human Wizard",
            "If it's neither day nor night, it becomes day as this creature enters.\nWhenever day becomes night or night becomes day, draw a card.",
        );
        assert!(
            s.contains("AsEnters { what: Objects { quant: SelfRef")
                && s.contains(
                    "If { order: Leading, cond: TimeOfDay(None), then: [ItBecomes(Day)] }"
                )
                && s.contains("trigger: When(DayNightChanges)"),
            "{s}"
        );
        // Near miss: another condition before "as this creature enters" is
        // not this rule.
        let s = trees_of(
            "Creature — Human Wizard",
            "If it's your turn, it becomes day as this creature enters.",
        );
        assert!(!s.contains("AsEnters"), "{s}");
    }

    #[test]
    fn until_your_next_end_step_is_a_duration() {
        let s = trees_of(
            "Artifact",
            "{T}: Exile the top card of your library. Until your next end step, you may play it.",
        );
        assert!(s.contains("dur: UntilYourNextEndStep"), "{s}");
        // Near miss: the next end step, anyone's, is not this.
        let s = trees_of(
            "Artifact",
            "{T}: Exile the top card of your library. Until the next end step, you may play it.",
        );
        assert!(!s.contains("UntilYourNextEndStep"), "{s}");
    }

    #[test]
    fn two_counts_added_are_a_sum() {
        let s = trees_of(
            "Legendary Planeswalker — Ajani",
            "+1: You gain life equal to the number of creatures you control plus the number of planeswalkers you control.",
        );
        assert!(s.contains("n: Sum(CountOf(Objects { quant: Plural, filter: Filter { alts: [[Type(\"creature\")]]"), "{s}");
        // Near miss: a number after "plus" is not a second count.
        let s = trees_of(
            "Sorcery",
            "You gain life equal to the number of creatures you control plus two.",
        );
        assert!(!s.contains("Sum(") && s.contains("Plus(CountOf("), "{s}");
    }

    #[test]
    fn full_party_is_four_and_the_thief_does_not_discard() {
        let s = trees_of(
            "Legendary Creature — Human Rogue",
            "Whenever one or more creatures you control deal combat damage to one or more players, draw a card, then discard a card. If you have a full party, instead draw three cards.",
        );
        assert!(
            s.contains("effect: [Run([Draw { who: You, n: N(1) }, Discard {")
                && s.contains(
                    "Instead { cond: AmountIs { n: PartySize(You), op: Eq, value: N(4) }"
                ),
            "{s}"
        );
        // Near miss: a draw after a draw and a mill replaces only the mill's
        // instruction, as any one-instruction "instead" does.
        let s = trees_of(
            "Legendary Creature — Human Rogue",
            "Whenever this creature attacks, draw a card, then mill a card. If you have a full party, instead draw three cards.",
        );
        assert!(!s.contains("Run(["), "{s}");
        // Near miss: "a party" is not a full one.
        let s = trees_of(
            "Creature — Human Cleric",
            "At the beginning of combat on your turn, if you have a party, this creature gets +1/+1 until end of turn.",
        );
        assert!(!s.contains("PartySize"), "{s}");
    }

    #[test]
    fn a_spell_returned_after_its_copy_is_the_spell_copied() {
        let s = trees_of(
            "Instant",
            "Copy target instant or sorcery spell, then return it to its owner's hand. You may choose new targets for the copy.",
        );
        assert!(
            s.contains("Copy { what: Objects { quant: Introduced(0)")
                && s.contains("Move { what: Objects { quant: Bound(0)")
                && !s.contains("quant: Made"),
            "{s}"
        );
        // Near miss: countering is no move off the stack, and a copy can be
        // countered, so "it" stays the copy.
        let s = trees_of(
            "Instant",
            "Copy target instant or sorcery spell, then counter it. You may choose new targets for the copy.",
        );
        assert!(
            s.contains("Counter { what: Objects { quant: Bound(0)"),
            "{s}"
        );
    }

    #[test]
    fn spectacle_discards_the_hand_instead_of_the_rummage() {
        let s = trees_of(
            "Creature — Human Shaman",
            "When this creature enters, discard a card, then draw a card. If this creature's spectacle cost was paid, instead discard your hand, then draw three cards.",
        );
        assert!(
            s.contains("effect: [Run([Discard {")
                && s.contains(
                    "Instead { cond: KeywordCostPaid(\"spectacle\"), then: [DiscardHand(You), Draw"
                ),
            "{s}"
        );
        // Near miss: the replacement says the two verbs in the other order,
        // so it restates neither, and replaces only the draw.
        let s = trees_of(
            "Creature — Human Shaman",
            "When this creature enters, discard a card, then draw a card. If this creature's spectacle cost was paid, instead draw three cards, then discard your hand.",
        );
        assert!(!s.contains("Run(["), "{s}");
    }

    #[test]
    fn blocked_this_turn_except_is_this_turns_restriction() {
        let s = trees_of(
            "Artifact Creature — Food Golem",
            "{1}: This creature can't be blocked this turn except by creatures with haste.",
        );
        assert!(
            s.contains("rule: CantBeBlockedExceptBy(Filter { alts: [[Type(\"creature\")]], kind: None, posts: [WithKeyword(\"haste\")]")
                && s.contains("dur: ThisTurn"),
            "{s}"
        );
        // Near miss: another restriction with "this turn except" is not
        // read by the rule.
        let s = trees_of(
            "Creature — Bear",
            "{1}: This creature can't block this turn except by creatures with haste.",
        );
        assert!(!s.contains("CantBeBlockedExceptBy"), "{s}");
    }

    #[test]
    fn soulbond_pair_is_this_creature_and_its_partner() {
        let s = trees_of(
            "Creature — Human Soldier",
            "As long as this creature is paired with another creature, both creatures have flying.",
        );
        assert!(
            s.contains("AsLongAs { order: Leading, cond: Paired(Objects { quant: SelfRef")
                && s.contains("Modify { what: Objects { quant: PairedPair"),
            "{s}"
        );
        let s = trees_of(
            "Creature — Human Soldier",
            "As long as this creature is paired with another creature, each of those creatures gets +2/+2.",
        );
        assert!(
            s.contains("Modify { what: Objects { quant: PairedPair"),
            "{s}"
        );
        // Near miss: "each of those creatures" after another condition is
        // not the pair.
        let s = trees_of(
            "Creature — Human Soldier",
            "As long as this creature is attacking, each of those creatures gets +2/+2.",
        );
        assert!(!s.contains("PairedPair"), "{s}");
    }

    #[test]
    fn a_die_row_chooses_as_it_resolves() {
        let s = trees_of(
            "Instant",
            "Roll a d20.\n1—14 | Choose any number of creatures. They block this turn if able.\n15—20 | Choose any number of creatures. They block this turn if able.",
        );
        assert!(
            s.contains(
                "DieRow { from: 1, to: Some(14), effect: [With { bind: [Objects { quant: AnyNumber"
            ) && !s.contains("Let {"),
            "{s}"
        );
        // Near miss: a target in a die row is still chosen as the spell is
        // cast (CR 601.2c), so the ability's `Let` binds it.
        let s = trees_of(
            "Instant",
            "Roll a d20.\n1—14 | Tap target creature. It doesn't untap during its controller's next untap step.\n15—20 | Tap target creature.",
        );
        assert!(s.contains("Let { bind: [Objects { quant: Target"), "{s}");
    }

    #[test]
    fn another_creature_on_an_aura_is_other_than_the_enchanted_one() {
        let text = "Enchant creature\nAt the beginning of the upkeep of enchanted creature's controller, this Aura deals damage equal to that creature's power to that player unless they sacrifice another creature of their choice.";
        let s = trees_of("Enchantment — Aura", text);
        assert!(
            s.contains("Sacrifice(Objects { quant: One, filter: Filter { alts: [[OtherThan(Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near misses: an Equipment that is a creature can be what "another
        // creature" excludes, and a quoted ability's "another" is other
        // than the creature that has it.
        let upkeep = "Equip {2}\nAt the beginning of your upkeep, put a +1/+1 counter on equipped creature, then sacrifice another creature.";
        let s = trees_of("Artifact Creature — Equipment Ox", upkeep);
        assert!(
            s.contains("quant: Another") && !s.contains("OtherThan("),
            "{s}"
        );
        let s = trees_of("Artifact — Equipment", upkeep);
        assert!(s.contains("[[OtherThan(Objects { quant: Bound(0)"), "{s}");
        let quoted = "Enchant creature\nEnchanted creature has \"Whenever another creature dies, put a +1/+1 counter on this creature.\"";
        let s = trees_of("Enchantment — Aura", quoted);
        assert!(
            s.contains("quant: Another") && !s.contains("OtherThan("),
            "{s}"
        );
    }

    #[test]
    fn other_creatures_on_an_aura_are_other_than_the_enchanted_one() {
        // Vampirism: the line names no enchanted creature to refer to.
        let s = trees_of(
            "Enchantment — Aura",
            "Enchant creature\nEnchanted creature gets +1/+1.\nOther creatures you control get -1/-1.",
        );
        assert!(
            s.contains("alts: [[OtherThan(Objects { quant: Enchanted, filter: Filter { alts: [[Type(\"creature\")]]")
                && !s.contains("State(Other)"),
            "{s}"
        );
        // Kusari-Gama: other than the blocker its trigger names.
        let s = trees_of(
            "Artifact — Equipment",
            "Equip {3}\nWhenever equipped creature deals damage to a blocking creature, this Equipment deals that much damage to each other creature defending player controls.",
        );
        assert!(
            s.contains(
                "Let { bind: [Objects { quant: One, filter: Filter { alts: [[State(Blocking)"
            ) && s.contains("[[OtherThan(Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: an Aura's "other enchantments" can be other than the
        // Aura itself, which is one.
        let s = trees_of(
            "Enchantment — Aura",
            "Enchant creature\nEnchanted creature gets +1/+1.\nOther enchantments you control get -1/-1.",
        );
        assert!(
            s.contains("State(Other)") && !s.contains("OtherThan("),
            "{s}"
        );
    }

    #[test]
    fn counters_a_player_has() {
        let s = trees_of(
            "Legendary Creature — Human Soldier",
            "This creature gets +1/+1 for each experience counter you have.",
        );
        assert!(
            s.contains("kind: Some(Counter(Some(\"experience\"))), posts: [OnPlayer(You)]"),
            "{s}"
        );
        // Near miss: a player named through each object of a loop.
        let s = trees_of(
            "Sorcery",
            "Each creature gets -1/-1 until end of turn for each poison counter its controller has.",
        );
        assert!(!s.contains("OnPlayer"), "{s}");
    }

    #[test]
    fn whenever_you_expend_a_number() {
        let s = trees_of(
            "Creature — Raccoon",
            "Whenever you expend 4, put a +1/+1 counter on this creature.",
        );
        assert!(s.contains("When(Expends { who: You, n: 4 })"), "{s}");
        // Near miss: "expend" names a number of mana (CR 700.14).
        let s = trees_of(
            "Creature — Raccoon",
            "Whenever you expend mana, put a +1/+1 counter on this creature.",
        );
        assert!(!s.contains("Expends"), "{s}");
    }

    #[test]
    fn a_cost_may_remove_any_number_of_counters() {
        let s = trees_of(
            "Land",
            "{T}, Remove any number of storage counters from this land: Add {U} for each storage counter removed this way.",
        );
        assert!(
            s.contains("RemoveCounters { n: AnyAmount, kind: \"storage\""),
            "{s}"
        );
        // Near miss: "any number of" what isn't counters is no such cost.
        let s = trees_of(
            "Land",
            "{T}, Remove any number of storage cards from this land: Add {U}.",
        );
        assert!(!s.contains("AnyAmount"), "{s}");
    }

    #[test]
    fn an_ability_word_may_carry_a_number() {
        let s = trees_of(
            "Creature — Dinosaur",
            "Descend 4 — This creature gets +2/+0 as long as there are four or more permanent cards in your graveyard.",
        );
        assert!(s.contains("Labelled { label: \"descend 4\""), "{s}");
        // Near miss: the number must stand just before the dash.
        let s = trees_of(
            "Creature — Dinosaur",
            "Descend 4 more — This creature gets +2/+0 as long as there are four or more permanent cards in your graveyard.",
        );
        assert!(!s.contains("Labelled"), "{s}");
    }

    #[test]
    fn monstrous_and_renowned_are_designations() {
        let s = trees_of(
            "Creature — Dragon",
            "When this creature becomes monstrous, draw a card.",
        );
        assert!(
            s.contains("When(BecomesDesignated { what: Objects { quant: SelfRef")
                && s.contains("designation: Monstrous"),
            "{s}"
        );
        let s = trees_of(
            "Creature — Lion",
            "As long as this creature is renowned, it has vigilance.",
        );
        assert!(s.contains("State(Designated(Renowned))"), "{s}");
        // Near miss: "prepared" is no designation a permanent becomes.
        let s = trees_of(
            "Creature — Wizard",
            "When this creature becomes prepared, draw a card.",
        );
        assert!(!s.contains("BecomesDesignated"), "{s}");
    }

    #[test]
    fn a_creature_exploits_a_creature() {
        let s = trees_of(
            "Creature — Zombie",
            "When this creature exploits a creature, draw a card.",
        );
        assert!(
            s.contains("trigger: When(Exploits { by: Objects { quant: SelfRef"),
            "{s}"
        );
        // Near miss: "exploits" names what was sacrificed.
        let s = trees_of(
            "Creature — Zombie",
            "When this creature exploits, draw a card.",
        );
        assert!(!s.contains("Exploits"), "{s}");
    }

    #[test]
    fn doesnt_untap_if_is_a_restriction_while_the_condition_holds() {
        let s = trees_of(
            "Land",
            "This land doesn't untap during your untap step if it has a depletion counter on it.",
        );
        assert!(
            s.contains(
                "Static([If { order: Trailing, cond: HasCounter { what: Objects { quant: SelfRef"
            ) && s.contains("rule: DoesntUntap(You)"),
            "{s}"
        );
        // Every restriction reads its trailing "if" the same way.
        let s = trees_of(
            "Creature — Bear",
            "This creature can't block if you control a Swamp.",
        );
        assert!(
            s.contains("Static([If { order: Trailing, cond: YouControl(")
                && s.contains("rule: CantBlock"),
            "{s}"
        );
        // Near miss: a static that isn't a restriction is not read here.
        let s = trees_of(
            "Creature — Bear",
            "This creature gets +1/+1 if you control a Swamp.",
        );
        assert!(!s.contains("If { order: Trailing"), "{s}");
    }

    #[test]
    fn defending_player_condition_goes_inside_the_restriction() {
        let s = trees_of(
            "Creature — Human Warrior",
            "This creature can't attack if defending player controls an untapped land.",
        );
        assert!(
            s.contains("rule: Unless(CantAttack, Not(PlayerControls(DefendingPlayer,")
                && !s.contains("If {"),
            "{s}"
        );
        let s = trees_of(
            "Creature — Beeble",
            "This creature can't be blocked as long as defending player controls an artifact.",
        );
        assert!(
            s.contains("rule: Unless(CantBeBlocked, Not(PlayerControls(DefendingPlayer,"),
            "{s}"
        );
        // Near miss: the same trailing "if" about you stays static-wide.
        let s = trees_of(
            "Creature — Human Warrior",
            "This creature can't block if you control an untapped land.",
        );
        assert!(
            s.contains("Static([If { order: Trailing, cond: YouControl(") && !s.contains("Unless("),
            "{s}"
        );
    }

    #[test]
    fn blocks_this_turn_names_the_attacker_not_the_blocker() {
        let s = trees_of("Instant", "Target creature blocks this turn if able.");
        assert!(s.contains("rule: BlocksThisTurn(None)"), "{s}");
        // "it" is the creature you control, never the blocker itself.
        let s = trees_of(
            "Instant",
            "Put a +1/+1 counter on target creature you control. Another target creature blocks it this turn if able.",
        );
        assert!(
            s.contains("posts: [Controller(You)], or: None } }], ability:")
                && s.contains("rule: BlocksThisTurn(Some(Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: a requirement says "if able".
        let s = trees_of("Instant", "Target creature blocks this turn.");
        assert!(!s.contains("BlocksThisTurn"), "{s}");
    }

    #[test]
    fn assigns_no_combat_damage_and_the_attacking_creature_is_the_attacker() {
        let aura = |event: &str| {
            trees_of(
                "Enchantment — Aura",
                &format!("Enchant creature\nWhenever enchanted creature {event}, its controller may have it deal damage equal to its power to another target creature. If that player does, the attacking creature assigns no combat damage this turn."),
            )
        };
        // The attacker the trigger names, so the target is said once and
        // never bound.
        let s = aura("attacks and isn't blocked");
        assert!(
            s.contains("rule: AssignsNoCombatDamage, dur: ThisTurn")
                && s.contains("Let { bind: [Objects { quant: Enchanted")
                && !s.contains("}, Objects { quant: OtherTarget"),
            "{s}"
        );
        // Near miss: a blocking creature isn't the attacking one.
        let s = aura("blocks");
        assert!(s.contains("}, Objects { quant: OtherTarget"), "{s}");
        // Near miss: "assigns no damage" isn't combat damage.
        let s = trees_of(
            "Creature — Bear",
            "Whenever this creature attacks, it assigns no damage this turn.",
        );
        assert!(!s.contains("AssignsNoCombatDamage"), "{s}");
    }

    #[test]
    fn the_number_of_opponents_you_have_counts_your_opponents() {
        let s = trees_of(
            "Creature — Rat",
            "When this creature enters, draw cards equal to the number of opponents you have.",
        );
        assert!(
            s.contains("n: CountOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Opponent), posts: [], or: None } })"),
            "{s}"
        );
        // Near miss: "you have" that goes on says something about you, and
        // isn't read as the end of the count.
        let lines = read_face(
            &Face {
                name: "Some Card",
                type_line: "Creature — Rat",
                text: "When this creature enters, draw a card for each opponent you have more life than.",
            },
            "Some Card",
        );
        match &lines[0].parsed {
            Err(b) => assert_ne!(b.at, "more", "{}", b.read),
            Ok(a) => panic!("{a:?}"),
        }
    }

    #[test]
    fn kinship_reveals_the_card_it_compares_not_itself() {
        let s = trees_of(
            "Creature — Elf Shaman",
            "At the beginning of your upkeep, you may look at the top card of your library. If it shares a creature type with this creature, you may reveal it.",
        );
        assert!(
            s.contains(
                "posts: [SharesType { card_type: \"creature\", with: Some(Objects { quant: SelfRef"
            ) && s.contains("Reveal { who: You, what: Objects { quant: Bound(0)"),
            "{s}"
        );
        // Near miss: a type shared with nothing named is not this test.
        let s = trees_of(
            "Creature — Elf Shaman",
            "At the beginning of your upkeep, you may look at the top card of your library. If it shares a creature type, you may reveal it.",
        );
        assert!(!s.contains("SharesType"), "{s}");
        // Near miss: the card as the condition's own object stays the "it"
        // after it.
        let s = trees_of(
            "Creature — Elf Shaman",
            "At the beginning of your upkeep, look at the top card of your library. If this creature is tapped, untap it.",
        );
        assert!(s.contains("Untap(Objects { quant: SelfRef"), "{s}");
    }

    #[test]
    fn descendants_path_casts_the_revealed_card_not_the_one_it_compares() {
        let s = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, reveal the top card of your library. If it's a creature card that shares a creature type with a creature you control, you may cast it without paying its mana cost. If you don't cast it, put it on the bottom of your library.",
        );
        // Only the revealed card is bound; every "it" is it.
        assert!(
            s.contains("with: Some(Objects { quant: One")
                && s.contains("Cast { verb: Cast, what: Objects { quant: Bound(0)")
                && !s.contains("Bound(1)"),
            "{s}"
        );
        // Near miss: an object chosen outside the condition, then compared
        // as its subject, stays the "it" after it.
        let s = trees_of(
            "Creature — Elf Shaman",
            "When this creature enters, choose a creature you control. If it shares a creature type with this creature, put a +1/+1 counter on it.",
        );
        assert!(
            s.contains("kind: \"+1/+1\", on: Objects { quant: Bound(0)"),
            "{s}"
        );
    }

    #[test]
    fn keywords_set_off_by_semicolons_are_one_keyword_line() {
        let s = trees_of(
            "Creature — Pegasus",
            "Flying; banding (Any creatures with banding, and up to one without, can attack in a band.)",
        );
        assert!(
            s.contains(
                "Keywords([Keyword { name: \"flying\", param: None }, Keyword { name: \"banding\""
            ),
            "{s}"
        );
        // Near miss: what follows a semicolon must be a keyword.
        let s = trees_of(
            "Creature — Pegasus",
            "Flying; this creature attacks each combat if able.",
        );
        assert!(!s.contains("Keywords("), "{s}");
    }

    #[test]
    fn for_each_creature_in_your_party() {
        let s = trees_of(
            "Sorcery",
            "This spell costs {1} less to cast for each creature in your party.",
        );
        assert!(s.contains("per: PartySize(You)"), "{s}");
        let s = trees_of(
            "Creature — Kor Warrior",
            "When this creature enters, put a +1/+1 counter on it for each creature in your party.",
        );
        assert!(s.contains("n: PartySize(You)"), "{s}");
        // Near miss: another player's party is not read.
        let s = trees_of(
            "Sorcery",
            "This spell costs {1} less to cast for each creature in their party.",
        );
        assert!(!s.contains("PartySize"), "{s}");
    }

    #[test]
    fn prototype_partner_and_for_mirrodin() {
        let s = trees_of("Artifact Creature — Golem", "Prototype {1}{U}{U} — 2/1");
        assert!(
            s.contains("Prototype { cost: Mana([\"1\", \"U\", \"U\"])"),
            "{s}"
        );
        let s = trees_of("Legendary Creature — Human", "Partner—Friends forever");
        assert!(
            s.contains("PartnerText(FriendsForever)") && !s.contains("Labelled"),
            "{s}"
        );
        let s = trees_of("Artifact — Equipment", "For Mirrodin!");
        assert!(s.contains("\"for mirrodin!\""), "{s}");
        // Near misses: a text CR 702.124i doesn't name, and a size after
        // another keyword's cost.
        let s = trees_of("Legendary Creature — Human", "Partner—Best friends");
        assert!(!s.contains("PartnerText"), "{s}");
        let s = trees_of("Creature — Golem", "Kicker {1}{U} — 2/1");
        assert!(!s.contains("Prototype"), "{s}");
    }

    #[test]
    fn they_can_attack_as_though_they_didnt_have_defender() {
        let s = trees_of(
            "Enchantment",
            "Creatures you control can attack as though they didn't have defender.",
        );
        assert!(s.contains("AttacksDespiteDefender"), "{s}");
        // Near miss: another pronoun names someone else.
        let s = trees_of(
            "Enchantment",
            "Creatures you control can attack as though we didn't have defender.",
        );
        assert!(!s.contains("AttacksDespiteDefender"), "{s}");
    }

    #[test]
    fn damage_to_itself_is_dealt_to_its_source() {
        let s = trees_of(
            "Instant",
            "Target creature deals damage to itself equal to its power.",
        );
        assert!(s.contains("to: [Itself]"), "{s}");
        let s = trees_of(
            "Sorcery",
            "Each creature deals damage to itself equal to its power.",
        );
        assert!(
            s.contains("PowerOf(Objects { quant: Itself") && s.contains("to: [Itself]"),
            "{s}"
        );
        // Near miss: with no source said, "itself" names nothing.
        let s = trees_of("Artifact", "{1}: Deal 1 damage to itself.");
        assert!(!s.contains("Itself"), "{s}");
    }

    #[test]
    fn a_minus_zero_counter_keeps_its_sign() {
        let s = trees_of(
            "Creature — Wall",
            "Put a -0/-1 counter on this creature: Add {G}.",
        );
        assert!(s.contains("kind: \"-0/-1\""), "{s}");
        // Near misses: a zero beside a positive part is "+0", and a zero
        // toughness takes the power's sign.
        let s = trees_of(
            "Creature — Wall",
            "{T}: Put a +0/+1 counter on target creature.",
        );
        assert!(s.contains("kind: \"+0/+1\""), "{s}");
        let s = trees_of(
            "Creature — Wall",
            "{T}: Put a +1/+0 counter on target creature.",
        );
        assert!(s.contains("kind: \"+1/+0\""), "{s}");
    }

    #[test]
    fn a_target_in_a_loop_body_is_chosen_once() {
        let s = trees_of(
            "Sorcery",
            "Target creature gets +1/+1 until end of turn for each creature you control.",
        );
        assert!(
            s.starts_with("[Some(Let { bind: [Objects { quant: Target")
                && s.contains("Modify { what: Objects { quant: Introduced(1)"),
            "{s}"
        );
        // Near miss: a leading "for each" says a target per pass
        // (Quarantine Field's ruling).
        let s = trees_of(
            "Enchantment",
            "When this enchantment enters, for each creature you control, exile up to one target nonland permanent an opponent controls.",
        );
        assert!(
            !s.contains("Let {") && s.contains("ForEach { order: Leading"),
            "{s}"
        );
    }

    #[test]
    fn a_delayed_triggers_loop_target_is_chosen_once_per_trigger() {
        // Roads Go Ever, Ever On: each attack's trigger targets once.
        let s = trees_of(
            "Sorcery",
            "Whenever you attack this turn, target creature you control gets +1/+1 until end of turn for each Plains you control.",
        );
        assert!(
            !s.contains("Let {")
                && s.contains("DelayedWhenever { event: YouAttack, then: [With { bind: [Objects { quant: Target")
                && s.contains("Modify { what: Objects { quant: Introduced(1)"),
            "{s}"
        );
        // Near miss: a target in the delayed trigger's event is chosen as
        // the spell is cast (Graceful Reprieve).
        let s = trees_of(
            "Instant",
            "When target creature dies this turn, return that card to the battlefield under its owner's control.",
        );
        assert!(
            s.starts_with("[Some(Let { bind: [Objects { quant: Target"),
            "{s}"
        );
    }

    #[test]
    fn that_creature_after_a_spell_or_ability_is_the_creature() {
        let s = format!(
            "{:?}",
            read_face(
                &Face { name: "Some Card", type_line: "Creature — Raccoon Warrior", text: "Whenever a creature you control becomes the target of a spell or ability an opponent controls, put a +1/+1 counter on target creature you control other than that creature." },
                "Some Card"
            )
            .iter()
            .map(|l| l.parsed.as_ref().ok())
            .collect::<Vec<_>>()
        );
        assert!(
            s.starts_with("[Some(Let { bind: [Objects { quant: One, filter: Filter { alts: [[Type(\"creature\")]]")
                && s.contains("OtherThanObject(Objects { quant: Bound(0)"),
            "{s}"
        );
    }

    #[test]
    fn that_spell_or_abilitys_controller_is_still_the_spells() {
        let s = format!(
            "{:?}",
            read_face(
                &Face { name: "Some Card", type_line: "Enchantment — Aura", text: "Whenever enchanted creature becomes the target of a spell or ability, that spell or ability's controller gains control of that creature." },
                "Some Card"
            )
            .iter()
            .map(|l| l.parsed.as_ref().ok())
            .collect::<Vec<_>>()
        );
        assert!(
            s.contains("by: ControllerOf(Objects { quant: Bound(1), filter: Filter { alts: [], kind: Some(SpellOrAbility)")
                && s.contains("GainControl { what: Objects { quant: Bound(0)"),
            "{s}"
        );
    }

    #[test]
    fn a_card_name_of_types_is_one_choice_with_their_filter() {
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Choose a nonartifact, nonland card name. Target player discards a card.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(s.contains("Choose(CardName(Filter { alts: [[Non(\"artifact\"), Non(\"land\")]], kind: Some(Card), posts: [], or: None }))"), "{s}");
    }

    #[test]
    fn a_card_name_takes_no_state_of_an_object() {
        // A name is not an object: "tapped" describes a permanent, never a name.
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Choose a tapped creature card name. Target player discards a card.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("CardName"), "{s}");
    }

    #[test]
    fn a_static_gain_of_a_quoted_ability_is_have() {
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text:
                "Lands your opponents control lose all abilities, and they gain \"{T}: Add {C}.\"",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(s.contains("Loses {") && s.contains("HasAbility {"), "{s}");
    }

    #[test]
    fn a_gain_with_a_duration_is_no_static_have() {
        // "until end of turn" makes it an effect's grant, not a static's.
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "Lands your opponents control gain \"{T}: Add {C}.\" until end of turn.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("HasAbility"), "{s}");
    }

    #[test]
    fn a_static_gain_takes_only_a_quoted_ability() {
        // [static-gain-is-have] is a granted ability's row; "gain flying" in a
        // static is not read by it.
        let face = Face {
            name: "Some Card",
            type_line: "Enchantment",
            text: "Creatures your opponents control lose all abilities and gain flying.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("Loses"), "{s}");
    }

    #[test]
    fn any_card_name_is_a_card_name_and_takes_no_types() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Artifact",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let any = read("As this artifact enters, choose any card name.");
        assert!(
            any.contains("Choose(CardName(Filter { alts: [], kind: Some(Card)"),
            "{any}"
        );
        // [any-card-name] is the bare phrase alone.
        let typed = read("As this artifact enters, choose any nonland card name.");
        assert!(!typed.contains("CardName"), "{typed}");
    }

    #[test]
    fn a_card_put_into_a_graveyard_this_way_is_one_the_verb_put_there() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let yard = read("Destroy all creatures. Return a creature card put into a graveyard this way to the battlefield under your control.");
        assert!(yard.contains("PutIntoThisWay(AGraveyard)"), "{yard}");
        let theirs = read("Target player mills four cards. You draw a card for each creature card put into their graveyard this way.");
        assert!(
            theirs.contains("PutIntoThisWay(Graveyard(That))"),
            "{theirs}"
        );
        // [put-into-this-way] is graveyards alone.
        let hand = read("Destroy all creatures. Return a creature card put into your hand this way to the battlefield under your control.");
        assert!(!hand.contains("PutIntoThisWay"), "{hand}");
    }

    #[test]
    fn a_group_choosing_between_two_verbs_is_not_read_as_one_choice() {
        // Each of them chooses, and the verb after "or" is not yours alone.
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "You and target opponent each discard a card or sacrifice a permanent.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(!s.contains("Or(["), "{s}");
        let you = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text: "Discard a card or sacrifice a permanent.",
        };
        let s = format!(
            "{:?}",
            read_face_unresolved(&you, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(s.contains("Or([Discard"), "{s}");
    }

    #[test]
    fn mana_that_cant_be_spent_on_a_use_pays_for_the_rest() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Artifact",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let cast = read("{T}: Add {C}{C}. This mana can't be spent to cast nonartifact spells.");
        assert!(cast.contains("SpendNot([Cast("), "{cast}");
        let generic =
            read("{T}: Add {W}{U}{B}{R}{G}. This mana can't be spent to pay generic mana costs.");
        assert!(generic.contains("SpendNot([GenericCosts])"), "{generic}");
        // [spend-not] reads generic costs alone.
        let colored =
            read("{T}: Add {W}{U}{B}{R}{G}. This mana can't be spent to pay colored mana costs.");
        assert!(!colored.contains("SpendNot"), "{colored}");
    }

    #[test]
    fn a_target_players_three_zones_name_one_target() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Sorcery",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let target = read("Search target opponent's graveyard, hand, and library for any number of cards and exile them.");
        assert!(
            target.contains("zones: [Graveyard(TargetOpponent), Hand(That), Library(That)]"),
            "{target}"
        );
        // [target-opponent-choice]: only a target player is chosen once.
        let yours = read(
            "Search your graveyard, hand, and library for any number of cards and exile them.",
        );
        assert!(
            yours.contains("zones: [Graveyard(You), Hand(You), Library(You)]"),
            "{yours}"
        );
    }

    #[test]
    fn its_a_land_as_long_as_a_counter_is_on_it() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Legendary Creature — Leviathan",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let land = read("As long as Some Card has a slumber counter on it, it's a land.");
        assert!(land.contains("types: Listed([Type(\"land\")])"), "{land}");
        // Only what a type line says: "it's attacking" is a state, no type.
        let state = read("As long as Some Card has a slumber counter on it, it's attacking.");
        assert!(!state.contains("Is {"), "{state}");
    }

    #[test]
    fn the_chosen_players_upkeep_and_a_count_minus_a_number() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Artifact",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let vise = read("As this artifact enters, choose an opponent.\nAt the beginning of the chosen player's upkeep, this artifact deals X damage to that player, where X is the number of cards in their hand minus 4.");
        assert!(vise.contains("At(Upkeep(ChosenPlayers))"), "{vise}");
        assert!(vise.contains("x: Minus(CountOf("), "{vise}");
        assert!(vise.contains("N(4)) }"), "{vise}");
        // [measure-minus]: X is never said by itself.
        let itself = read("At the beginning of your upkeep, you gain X life, where X is the number of cards in your hand minus X.");
        assert!(!itself.contains("Minus("), "{itself}");
        // [chosen-players-step]: "the chosen player" only, as Player::Chosen is.
        let opponent = read("At the beginning of the chosen opponent's upkeep, you gain 1 life.");
        assert!(!opponent.contains("ChosenPlayers"), "{opponent}");
    }

    #[test]
    fn damage_that_would_be_dealt_is_prevented_and_the_rest_follows() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature — Hydra",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let hydra = read("If damage would be dealt to this creature, prevent that damage. Put a -1/-1 counter on this creature for each 1 damage prevented this way.");
        assert!(hydra.contains("event: DealsDamageTo { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Source)"), "{hydra}");
        assert!(
            hydra.contains("instead: [PreventThatDamage, PutCounters { n: DamagePrevented"),
            "{hydra}"
        );
        // [damage-would-be-dealt]: "noncombat" is read, no other word is.
        let combat = read("If combat damage would be dealt to this creature, prevent that damage.");
        assert!(!combat.contains("Replacement"), "{combat}");
        // [prevented-each-point]: once per 1 damage, not per 2.
        let two = read("If damage would be dealt to this creature, prevent that damage. Put a -1/-1 counter on this creature for each 2 damage prevented this way.");
        assert!(!two.contains("DamagePrevented"), "{two}");
        // [prevention-rest]: a sentence led by "if" is not the effect's rest.
        let cond = read("If damage would be dealt to this creature, prevent that damage. If it's your turn, draw a card.");
        assert!(!cond.contains("PreventThatDamage, "), "{cond}");
    }

    #[test]
    fn a_spell_shield_does_its_rest_each_time_it_prevents() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Instant",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let glow = read("Prevent the next 3 damage that would be dealt to any target this turn. You gain life equal to the damage prevented this way.");
        assert!(
            glow.contains("dur: ThisTurn, then: [GainLife { who: You, n: DamagePrevented }] }"),
            "{glow}"
        );
        let next = read("The next time a source of your choice would deal damage to you this turn, prevent that damage. You gain life equal to the damage prevented this way.");
        assert!(
            next.contains("then: [PreventThatDamage, GainLife { who: You, n: DamagePrevented }] }"),
            "{next}"
        );
        // [prevention-rest]: a delayed trigger that counts the damage
        // later is set up at resolution, not done by the shield.
        let later = read("Prevent the next 3 damage that would be dealt to target creature this turn. At the beginning of the next end step, put a +1/+1 counter on that creature for each 1 damage prevented this way.");
        assert!(later.contains("then: [] }, Delayed"), "{later}");
        // A sentence that doesn't count the damage prevented is the spell's.
        let draw = read(
            "Prevent the next 3 damage that would be dealt to any target this turn. Draw a card.",
        );
        assert!(draw.contains("then: [] }, Draw"), "{draw}");
    }

    #[test]
    fn any_opponent_may_is_each_and_if_a_player_does_is_any_of_them() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Creature — Demon",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let demon = read("At the beginning of each combat, any opponent may sacrifice a creature of their choice. If a player does, tap this creature and put a +1/+1 counter on it.");
        assert!(
            demon.contains("May { who: EachOpponent, then: [Sacrifice { who: EachOpponent"),
            "{demon}"
        );
        assert!(demon.contains("IfYouDo([Tap("), "{demon}");
        // [any-player-may]: only "any player", "any opponent" and "any
        // other player" name the group.
        let one = read("At the beginning of each combat, any one opponent may sacrifice a creature of their choice. If a player does, tap this creature.");
        assert!(!one.contains("EachOpponent"), "{one}");
        // "that player" after "if a player does" is each player who did,
        // which one branch can't say.
        let each = read("At the beginning of your upkeep, each player may put two +1/+1 counters on a creature they control. If a player does, creatures that player controls can't attack you until your next turn.");
        assert!(!each.contains("IfYouDo"), "{each}");
    }

    #[test]
    fn unless_you_revealed_a_card_this_way() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Land",
                text,
            };
            format!(
                "{:?}",
                read_face_unresolved(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let beach = read("This land enters tapped unless you revealed a Soldier card this way or you control a Soldier.");
        assert!(
            beach.contains("unless: Or([ThisWay(Reveals { who: You"),
            "{beach}"
        );
        // [revealed-this-way]: a reveal not said to be "this way" is no
        // earlier reveal of the ability's own.
        let bare = read(
            "This land enters tapped unless you revealed a Soldier card or you control a Soldier.",
        );
        assert!(!bare.contains("Reveals"), "{bare}");
    }

    #[test]
    fn revealed_a_dragon_as_you_cast_this_spell() {
        let read = |text: &str| {
            let face = Face {
                name: "Some Card",
                type_line: "Instant",
                text,
            };
            format!(
                "{:?}",
                read_face(&face, "Some Card")
                    .iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let scorn = read("Counter target spell unless its controller pays {1}. If you revealed a Dragon card or controlled a Dragon as you cast this spell, counter that spell instead.");
        assert!(
            scorn.contains("cond: AsYouCastIt(Or([ThisWay(Reveals { who: You"),
            "{scorn}"
        );
        // "that spell" is the target, never the revealed card.
        assert!(!scorn.contains("With {"), "{scorn}");
        // [revealed-as-you-cast]: only said of the cast.
        let bare = read("If you revealed a Dragon card or controlled a Dragon, draw a card.");
        assert!(!bare.contains("Reveals"), "{bare}");
    }

    pub(super) fn read_bound(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        golden::Entry {
            card: "Some Card".into(),
            face: face.name.into(),
            type_line: type_line.into(),
            text: text.into(),
            mana_cost: String::new(),
        }
        .trees()
        .join("\n")
    }

    #[test]
    fn a_trailing_for_each_of_takes_a_reference() {
        // Spoils of the Vault: one loss of a life per card the clause before
        // exiled ([for-each-of], [for-each-is-the-amount]).
        let a = read_bound(
            "Instant",
            "Exile the top three cards of your library, and you lose 1 life for each of the exiled cards.",
        );
        assert!(
            a.contains("LoseLife { who: You, n: CountOf(Objects { quant: Bound(0)")
                && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: "of" before a description, not a reference, stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Sorcery",
                text: "You gain 1 life for each of your opponents.",
            },
            "Some Card",
        );
        assert!(
            lines[0].parsed.is_err(),
            "{:?}",
            lines[0].parsed.as_ref().ok()
        );
    }

    #[test]
    fn a_die_rolls_modifier_is_part_of_the_roll() {
        // Gale's Redirection: the rows read the roll plus the exiled spell's
        // mana value (CR 706.2), and the rows' "the exiled card" is that
        // spell ([die-roll-add]).
        let a = read_bound(
            "Instant",
            "Exile target spell, then roll a d20 and add that spell's mana value.\n1—14 | You may cast the exiled card for as long as it remains exiled.\n15+ | You may cast the exiled card without paying its mana cost for as long as it remains exiled.",
        );
        assert!(
            a.contains(
                "RollDie { sides: 20, add: Some(ManaValueOf(Objects { quant: Bound(0) /* target */"
            ) && a.contains("LinkedBound { line: 0, binder: 0 }")
                && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: "and add" mana after a roll is another effect, not a
        // modifier.
        let m = read_bound("Artifact", "{T}: Roll a d20 and add {G}.");
        assert!(
            m.contains("RollDie { sides: 20, add: None }, AddMana("),
            "{m}"
        );
    }

    #[test]
    fn an_opponent_at_random_is_chance_s_pick() {
        // The Ruinous Powers ([at-random]).
        let a = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, choose an opponent at random. You draw a card.",
        );
        assert!(a.contains("Choose(Opponent(AtRandom))"), "{a}");
        let b = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, choose an opponent. You draw a card.",
        );
        assert!(b.contains("Choose(Opponent(Chosen))"), "{b}");
        // Near miss: "at random" said of no player is not the choice's.
        let c = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, choose an opponent at will. You draw a card.",
        );
        assert!(!c.contains("Choose(Opponent("), "{c}");
    }

    #[test]
    fn the_chosen_creature_is_the_one_bolster_chose() {
        // Optimus Prime, Hero ([bolster-chooses]).
        let a = read_bound(
            "Legendary Artifact Creature — Robot",
            "Whenever you attack, bolster 2. The chosen creature gains trample until end of turn.",
        );
        assert!(
            a.contains("With { bind: [/* ")
                && a.contains("quant: Bound(0)")
                && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: another keyword action that chooses nothing introduces
        // nothing for "the chosen creature".
        let b = read_bound(
            "Legendary Artifact Creature — Robot",
            "Whenever you attack, proliferate. The chosen creature gains trample until end of turn.",
        );
        assert!(b.contains("Unresolved"), "{b}");
    }

    #[test]
    fn convert_is_transform() {
        // Goldbug, Humanity's Ally ([convert-is-transform]).
        let a = trees_of(
            "Legendary Artifact Creature — Robot",
            "Whenever you cast your second spell each turn, convert Some Card.",
        );
        assert!(a.contains("Transform(Objects { quant: SelfRef"), "{a}");
        // Near miss: "convert" with no permanent after it is not read.
        let b = trees_of(
            "Legendary Artifact Creature — Robot",
            "Whenever you cast your second spell each turn, convert {C} into {R}.",
        );
        assert!(!b.contains("Transform("), "{b}");
    }

    #[test]
    fn a_six_sided_die_is_a_d6() {
        // Vegetation Abomination ([six-sided-die]).
        let a = trees_of(
            "Creature — Plant Horror",
            "{T}, Sacrifice this creature: Roll a six-sided die. You gain life equal to the result.",
        );
        assert!(a.contains("RollDie { sides: 6, add: None }"), "{a}");
        // Near miss: a die of no stated sides is no die this reads.
        let b = trees_of(
            "Creature — Plant Horror",
            "{T}, Sacrifice this creature: Roll a many-sided die. You gain life equal to the result.",
        );
        assert!(!b.contains("RollDie"), "{b}");
    }

    #[test]
    fn a_clash_and_who_won_it() {
        // Paperfin Rascal ([clash]).
        let a = trees_of(
            "Creature — Merfolk Rogue",
            "When this creature enters, clash with an opponent. If you win, put a +1/+1 counter on this creature.",
        );
        assert!(
            a.contains("effect: [Clash(AnOpponent), If { order: Leading, cond: WonClash"),
            "{a}"
        );
        // Near miss: a coin flip's "you win the flip" is no clash's.
        let b = trees_of(
            "Creature — Merfolk Rogue",
            "When this creature enters, flip a coin. If you win the flip, put a +1/+1 counter on this creature.",
        );
        assert!(
            b.contains("WonFlip(true)") && !b.contains("WonClash"),
            "{b}"
        );
    }

    #[test]
    fn skipping_your_next_turns() {
        // Eater of Days ([skip-next-turn]).
        let a = trees_of(
            "Artifact Creature — Leviathan",
            "When this creature enters, you skip your next two turns.",
        );
        assert!(
            a.contains("Skip { who: You, what: Next { n: 2, of: Turn } }"),
            "{a}"
        );
        // Near miss: another player's turn is no turn "you" skip.
        let b = trees_of(
            "Artifact Creature — Leviathan",
            "When this creature enters, you skip target opponent's next turn.",
        );
        assert!(!b.contains("Skip {"), "{b}");
    }

    #[test]
    fn any_player_may_pay_to_stop_it() {
        // Icy Prison ([unless-any-player]).
        let a = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, sacrifice this enchantment unless any player pays {3}.",
        );
        assert!(
            a.contains("who: APlayer, cost: [Mana(Mana([\"3\"]))]"),
            "{a}"
        );
        // Near miss: "any opponent" is no payer this reads.
        let b = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, sacrifice this enchantment unless any opponent pays {3}.",
        );
        assert!(!b.contains("Unless {"), "{b}");
    }

    #[test]
    fn your_hand_or_graveyard_is_either_zone() {
        // Nahiri, the Lithomancer ([hand-or-graveyard]).
        let a = trees_of(
            "Legendary Planeswalker — Nahiri",
            "−2: You may put an Equipment card from your hand or graveyard onto the battlefield.",
        );
        assert!(a.contains("In(AnyOf([Hand(You), Graveyard(You)]))"), "{a}");
        // Near miss: another player's two zones after "choose" are not read.
        let b = trees_of(
            "Sorcery",
            "Target opponent reveals their hand. You choose a nonland card from that player's graveyard or hand and exile it.",
        );
        assert!(!b.contains("AnyOf("), "{b}");
    }

    #[test]
    fn adamant_is_three_mana_of_one_color_spent() {
        // Cauldron's Gift ([adamant]).
        let a = trees_of(
            "Sorcery",
            "Adamant — If at least three black mana was spent to cast this spell, mill four cards.",
        );
        assert!(
            a.contains("cond: ManaSpent { mana: Mana([\"B\", \"B\", \"B\"])"),
            "{a}"
        );
        // Near miss: snow is no color, and is not read as one.
        let b = trees_of(
            "Sorcery",
            "Adamant — If at least three snow mana was spent to cast this spell, mill four cards.",
        );
        assert!(!b.contains("ManaSpent"), "{b}");
    }

    #[test]
    fn the_creature_you_control_is_never_the_one_you_dont() {
        // Joust ([controller-contradicts]).
        let a = read_bound(
            "Sorcery",
            "Choose target creature you control and target creature you don't control. The creature you control gets +2/+1 until end of turn.",
        );
        assert!(
            a.contains("Let { bind: [/* target */ Objects { quant: Target { n: N(1), up_to: false }, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(You)]")
                && a.contains("Modify { what: Objects { quant: Bound(0)"),
            "{a}"
        );
        // Near miss: "an opponent controls" doesn't contradict "you don't
        // control", so it still names that target.
        let b = read_bound(
            "Sorcery",
            "Choose target creature you control and target creature you don't control. The creature an opponent controls gets -2/-2 until end of turn.",
        );
        assert!(
            b.contains("Let { bind: [/* target */ Objects { quant: Target { n: N(1), up_to: false }, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [NotControlledBy(You)]")
                && b.contains("Modify { what: Objects { quant: Bound(0)"),
            "{b}"
        );
    }

    #[test]
    fn the_cards_in_your_hand_are_never_the_spell_just_cast() {
        // Mindmoil, Arjun ([cards-in-hand]).
        let a = read_bound(
            "Enchantment",
            "Whenever you cast a spell, put the cards in your hand on the bottom of your library in any order, then draw that many cards.",
        );
        assert!(
            a.contains("Move { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [In(Hand(You))]"),
            "{a}"
        );
        // Near miss: a card put into your hand is in your hand, so "the
        // card in your hand" after that event still names it.
        let b = read_bound(
            "Enchantment",
            "Whenever a card is put into your hand from your library, put the card in your hand on the bottom of your library.",
        );
        assert!(
            b.contains("Move { what: Objects { quant: Bound(0) /* trigger */, filter: Filter { alts: [], kind: Some(Card), posts: [In(Hand(You))]"),
            "{b}"
        );
    }

    #[test]
    fn you_have_more_than_an_opponent_or_each_opponent() {
        // Glorious Enforcer, Akuta, Born of Ash ([has-more]).
        let a = trees_of(
            "Creature — Angel",
            "At the beginning of each combat, if you have more life than an opponent, this creature gains double strike until end of turn.",
        );
        assert!(
            a.contains("HasMore { who: You, what: Life, than: AnOpponent }"),
            "{a}"
        );
        let b = trees_of(
            "Creature — Spirit",
            "At the beginning of your upkeep, if you have more cards in hand than each opponent, draw a card.",
        );
        assert!(
            b.contains("HasMore { who: You, what: CardsInHand, than: EachOpponent }"),
            "{b}"
        );
        // Near miss: "you have more" with no "than" compares nothing.
        let c = trees_of(
            "Creature — Spirit",
            "At the beginning of your upkeep, if you have more cards in hand, draw a card.",
        );
        assert!(!c.contains("HasMore"), "{c}");
    }

    #[test]
    fn granted_keyword_cost_is_each_objects_own_mana_cost() {
        // Varolz, Wire Surgeons ([keyword-cost-its]).
        let a = trees_of("Creature", "Each creature card in your graveyard has scavenge. The scavenge cost is equal to its mana cost.");
        assert!(
            a.contains(
                "KeywordCost { keyword: \"scavenge\", cost: [ManaCostOf(Objects { quant: Itself"
            ),
            "{a}"
        );
        let b = trees_of("Creature", "Each artifact creature card in your graveyard has encore. Its encore cost is equal to its mana cost.");
        assert!(b.contains("KeywordCost { keyword: \"encore\""), "{b}");
        // Near miss: "its" leads, but the cost is no mana cost.
        let c = trees_of("Creature", "Each artifact creature card in your graveyard has encore. Its encore cost is equal to its power.");
        assert!(!c.contains("KeywordCost"), "{c}");
    }

    #[test]
    fn one_bonus_or_the_other() {
        // Brightling ([pt-or-pt]).
        let a = trees_of(
            "Creature",
            "{1}: This creature gets +1/-1 or -1/+1 until end of turn.",
        );
        assert!(
            a.contains("effect: [Or([Modify { what: Objects { quant: SelfRef"),
            "{a}"
        );
        // Near miss: a target would be chosen twice, so it is refused.
        let b = trees_of(
            "Creature",
            "{1}: Target creature gets +1/-1 or -1/+1 until end of turn.",
        );
        assert!(!b.contains("Or([Modify"), "{b}");
    }

    #[test]
    fn wins_a_coin_flip() {
        // Tavern Scoundrel ([wins-coin-flip]).
        let a = trees_of("Creature", "Whenever you win a coin flip, draw a card.");
        assert!(a.contains("When(WinsFlip { who: You, won: true })"), "{a}");
        // Near miss: a "coin toss" is no flip the rules name.
        let b = trees_of("Creature", "Whenever you win a coin toss, draw a card.");
        assert!(!b.contains("WinsFlip"), "{b}");
    }

    #[test]
    fn five_or_more_mana_values_among() {
        // Snooping Newsie ([different-values-among]).
        let a = trees_of("Creature", "As long as there are five or more mana values among cards in your graveyard, this creature gets +2/+2.");
        assert!(
            a.contains("n: DifferentValuesAmong { stat: ManaValue"),
            "{a}"
        );
        // Near miss: "mana value among" with a stat after it is no count.
        let b = trees_of("Creature", "As long as there are five or more mana values greater than 2 among cards in your graveyard, this creature gets +2/+2.");
        assert!(!b.contains("DifferentValuesAmong"), "{b}");
    }

    #[test]
    fn energy_equal_to_an_amount() {
        // Robobrain War Mind ([energy-equal-to]).
        let a = trees_of("Creature", "When this creature enters, you get an amount of {E} equal to the number of artifact creatures you control.");
        assert!(a.contains("GetEnergy(CountOf("), "{a}");
        // Near miss: an amount with no "equal to" is no measure.
        let b = trees_of(
            "Creature",
            "When this creature enters, you get an amount of {E} of your choice.",
        );
        assert!(!b.contains("GetEnergy("), "{b}");
    }

    #[test]
    fn didnt_put_this_way_is_dont_put() {
        // Contagious Vorrac ([didnt-put]).
        let a = trees_of("Creature", "When this creature enters, look at the top four cards of your library. You may reveal a land card from among them and put it into your hand. Put the rest on the bottom of your library in a random order. If you didn't put a card into your hand this way, draw a card.");
        assert!(
            a.contains("If { order: Leading, cond: Not(ThisWay(Puts { who: You"),
            "{a}"
        );
        // Near miss: the past tense always says "this way".
        let b = trees_of("Creature", "When this creature enters, look at the top four cards of your library. You may reveal a land card from among them and put it into your hand. Put the rest on the bottom of your library in a random order. If you didn't put a card into your hand, draw a card.");
        assert!(!b.contains("Not(ThisWay(Puts"), "{b}");
    }

    #[test]
    fn double_its_power() {
        // Overclocked Electromancer ([double-its-power]).
        let a = trees_of(
            "Creature",
            "Whenever this creature attacks, double its power until end of turn.",
        );
        assert!(
            a.contains("Double { stats: [Power], of: Objects { quant: SelfRef"),
            "{a}"
        );
        // Near miss: "double its controller's life total" is a player's.
        let b = trees_of(
            "Creature",
            "Whenever this creature attacks, double its controller's life total.",
        );
        assert!(!b.contains("Double {"), "{b}");
    }

    #[test]
    fn opponents_you_attacked_this_turn() {
        // Militant Angel ([opponents-you-attacked]).
        let a = trees_of("Creature", "When this creature enters, create a number of 2/2 white Knight creature tokens with vigilance equal to the number of opponents you attacked this turn.");
        assert!(
            a.contains("kind: Some(Opponent), posts: [WereAttackedBy(You)]"),
            "{a}"
        );
        // Near miss: only players are attacked; "creatures you attacked
        // with" is no such post.
        let b = trees_of("Creature", "When this creature enters, create a number of 2/2 white Knight creature tokens equal to the number of creatures you attacked this turn.");
        assert!(!b.contains("WereAttackedBy"), "{b}");
    }

    #[test]
    fn during_turns_other_than_yours_is_not_your_turn() {
        // Mesa Lynx ([turns-other-than-yours]).
        let a = trees_of(
            "Creature",
            "During turns other than yours, this creature gets +0/+2.",
        );
        assert!(
            a.contains("AsLongAs { order: Leading, cond: NotYourTurn"),
            "{a}"
        );
        // Near miss: "turns other than" someone else's is no "not your turn".
        let b = trees_of(
            "Creature",
            "During turns other than your opponents', this creature gets +0/+2.",
        );
        assert!(!b.contains("NotYourTurn"), "{b}");
    }

    #[test]
    fn attached_to_an_object_without_thats() {
        // Kemba, Blastfire Bolt ([attached-to-object]).
        let a = trees_of("Legendary Creature — Cat", "At the beginning of your upkeep, create a 2/2 white Cat creature token for each Equipment attached to Some Card.");
        assert!(
            a.contains("posts: [AttachedTo(Objects { quant: SelfRef"),
            "{a}"
        );
        let b = read_bound("Instant", "Some Card deals 5 damage to target creature. Destroy all Equipment attached to that creature.");
        assert!(
            b.contains("posts: [AttachedTo(Objects { quant: Bound(0)"),
            "{b}"
        );
        // Near misses: a Curse is attached to a player, and a copy "attached
        // to that creature" enters attached.
        let c = trees_of("Enchantment — Aura Curse", "At the beginning of enchanted player's upkeep, this Aura deals damage to that player equal to the number of Curses attached to them.");
        assert!(!c.contains("AttachedTo("), "{c}");
        let d = trees_of("Creature", "Whenever this creature attacks, create a token that's a copy of target Aura attached to target creature.");
        assert!(!d.contains("AttachedTo("), "{d}");
    }

    #[test]
    fn a_subtype_alone_says_its_card_type() {
        // Fiery Annihilation ([subtype-implies-type]): an Equipment target is
        // no "that creature", so the replacement binds the creature target.
        let a = read_bound("Instant", "Some Card deals 5 damage to target creature. Exile up to one target Equipment attached to that creature. If that creature would die this turn, exile it instead.");
        assert!(
            a.contains("Let { bind: [/* target */ Objects { quant: Target { n: N(1), up_to: false }, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [], or: None } }], ability"),
            "{a}"
        );
        // Near miss: an Equipment is an artifact, so "that artifact" still
        // names the Equipment target.
        let b = read_bound(
            "Sorcery",
            "Gain control of target Equipment until end of turn. Untap that artifact.",
        );
        assert!(
            b.contains("Untap(Objects { quant: Bound(0)") && b.contains("Subtype(\"equipment\")"),
            "{b}"
        );
    }

    #[test]
    fn attach_to_another_is_other_than_where_it_was() {
        // Kitsune Mystic, Crown of the Ages ([another-than-attached]).
        let a = read_bound(
            "Creature",
            "{1}: Attach target Aura attached to a creature to another creature.",
        );
        assert!(
            a.contains("to: Objects(Objects { quant: One, filter: Filter { alts: [[OtherThan(Objects { quant: Bound(0)"),
            "{a}"
        );
        // Near miss: "another creature" after an Aura on a land shares no
        // kind with the land, so it stays other than the card.
        let b = read_bound(
            "Creature",
            "{1}: Attach target Aura attached to a land to another creature.",
        );
        assert!(b.contains("to: Objects(Objects { quant: Another"), "{b}");
    }

    #[test]
    fn attached_to_an_object_that_may_have_left_looks_back() {
        // Corrosive Ooze, Rhuk ([was-attached]).
        let a = read_bound("Creature", "Whenever this creature blocks or becomes blocked by an equipped creature, destroy all Equipment attached to that creature at end of combat.");
        assert!(
            a.contains("posts: [WasAttachedTo(Objects { quant: Bound(0)"),
            "{a}"
        );
        let b = read_bound("Legendary Creature", "Whenever an equipped creature you control other than Some Card attacks or dies, you may attach all Equipment attached to that creature to Some Card.");
        assert!(b.contains("posts: [WasAttachedTo("), "{b}");
        // Near misses: in a dies trigger, Equipment attached to a creature
        // the text doesn't refer back to is said in the present, and so is
        // "that creature" in a trigger no object leaves by.
        let c = read_bound("Creature", "Whenever a creature you control dies, destroy target Equipment attached to a creature.");
        assert!(
            c.contains("posts: [AttachedTo(") && !c.contains("WasAttachedTo"),
            "{c}"
        );
        let d = read_bound("Creature", "Whenever an equipped creature you control attacks, you may attach all Equipment attached to that creature to Some Card.");
        assert!(
            d.contains("posts: [AttachedTo(") && !d.contains("WasAttachedTo"),
            "{d}"
        );
    }

    #[test]
    fn it_after_a_linked_reference_is_that_object() {
        // The Creation of Avacyn, Wormfang Crab ([linked-it]).
        let saga = "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Search your library for a card, exile it face down, then shuffle.\nII — Turn the exiled card face up. If it's a creature card, you lose life equal to its mana value.\nIII — You may put the exiled card onto the battlefield if it's a creature card. If you don't put it onto the battlefield, put it into its owner's hand.";
        let a = read_bound("Enchantment — Saga", saga);
        // No "it" is this Saga (the SelfRef inside `ExiledWith` is).
        assert!(
            !a.replace("ExiledWith(Objects { quant: SelfRef", "")
                .contains("quant: SelfRef"),
            "{a}"
        );
        // Every card exiled with it, at least one of them a creature card
        // (its ruling; [exiled-with-it], b127).
        assert!(
            a.contains("cond: Is { what: Objects { quant: AtLeast(N(1)), filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith("),
            "{a}"
        );
        // Near miss: the card said between them is what "it" names.
        let b = read_bound("Enchantment — Saga", "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after II.)\nI — Search your library for a card, exile it face down, then shuffle.\nII — Turn the exiled card face up. Exile this Saga, then return it to the battlefield under its owner's control.");
        assert!(b.contains("OwnerOf(Objects { quant: SelfRef"), "{b}");
    }

    #[test]
    fn cast_at_instant_time_is_sacrificed_at_cleanup() {
        // Necromancy, Waylay ([cast-at-instant-time]).
        let a = trees_of("Enchantment", "You may cast this spell as though it had flash. If you cast it any time a sorcery couldn't have been cast, the controller of the permanent it becomes sacrifices it at the beginning of the next cleanup step.");
        assert!(
            a.contains("IfCastAtInstantTime { then: [Delayed { step: Cleanup(Next), then: [Sacrifice { who: ControllerOf("),
            "{a}"
        );
        let b = trees_of(
            "Instant",
            "Create three 2/2 white Knight creature tokens. Exile them at the beginning of the next cleanup step.",
        );
        assert!(b.contains("step: Cleanup(Next)"), "{b}");
        // Near miss: the same opening with another step is not this rule.
        let c = trees_of("Enchantment", "You may cast this spell as though it had flash. If you cast it any time a sorcery couldn't have been cast, the controller of the permanent it becomes sacrifices it at the beginning of the next end step.");
        assert!(!c.contains("IfCastAtInstantTime"), "{c}");
    }

    #[test]
    fn protection_from_each_of_your_opponents_is_from_players() {
        // Absolute Virtue, Courageous Resolve ([protection-from-player]).
        let a = trees_of(
            "Creature",
            "You have protection from each of your opponents.",
        );
        assert!(a.contains("param: Some(Player(EachOpponent))"), "{a}");
        // Near miss: their creatures are objects, not the players.
        let b = trees_of(
            "Instant",
            "Target creature gains protection from each of your opponents' creatures until end of turn.",
        );
        assert!(!b.contains("Player(EachOpponent)"), "{b}");
    }

    #[test]
    fn blocked_as_though_without_landwalk() {
        // Great Wall ([blocked-despite-landwalk]).
        let a = trees_of(
            "Enchantment",
            "Creatures with plainswalk can be blocked as though they didn't have plainswalk.",
        );
        assert!(a.contains("rule: BlockedDespite(\"plainswalk\")"), "{a}");
        // Near miss: no landwalk, no such rule.
        let b = trees_of(
            "Enchantment",
            "Creatures with flying can be blocked as though they didn't have flying.",
        );
        assert!(!b.contains("BlockedDespite"), "{b}");
    }

    #[test]
    fn the_next_damage_is_dealt_to_another_instead() {
        // Nomads en-Kor ([redirect-next]).
        let a = trees_of("Creature", "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead.");
        assert!(
            a.contains("RedirectNext { n: N(1), from: [Objects(Objects { quant: SelfRef"),
            "{a}"
        );
        // Near miss: without "instead" nothing says the damage is replaced.
        let b = trees_of("Creature", "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control.");
        assert!(!b.contains("RedirectNext"), "{b}");
    }

    #[test]
    fn damage_to_you_or_a_permanent_is_one_recipient() {
        // Reidane, Hedron-Field Purists ([recipient-or]).
        let a = trees_of("Creature", "If a source an opponent controls would deal damage to you or a permanent you control, prevent 1 of that damage.");
        assert!(
            a.contains("to: [Or([Player(You), Objects(Objects { quant: One"),
            "{a}"
        );
        // Near miss: in a trigger a later "that source" or "that creature"
        // would have to tell the source from the recipient, so the trigger
        // is not read this way.
        let b = trees_of("Creature", "Whenever a source an opponent controls deals damage to you or a permanent you control, that source's controller loses 2 life.");
        assert!(!b.contains("Or([Player(You)"), "{b}");
    }

    #[test]
    fn prevent_half_that_damage() {
        // Gisela ([prevent-some-of-that-damage]).
        let a = trees_of("Creature", "If a source would deal damage to you or a permanent you control, prevent half that damage, rounded up.");
        assert!(
            a.contains("PreventOfThatDamage(Half { of: ThatMany, round_up: true })"),
            "{a}"
        );
        // Near miss: a half with no rounding said is no number to prevent.
        let b = trees_of(
            "Creature",
            "If a source would deal damage to you or a permanent you control, prevent half that damage.",
        );
        assert!(!b.contains("PreventOfThatDamage(Half"), "{b}");
        // Hyperion: all of it but the number kept.
        let c = trees_of("Creature", "If a source would deal damage to you or a Hero you control, prevent all but 1 of that damage.");
        assert!(
            c.contains("PreventOfThatDamage(Minus(ThatMany, N(1)))"),
            "{c}"
        );
        // Near miss: "all but" must say of what.
        let d = trees_of(
            "Creature",
            "If a source would deal damage to you or a Hero you control, prevent all but 1 damage.",
        );
        assert!(!d.contains("PreventOfThatDamage(Minus"), "{d}");
    }

    #[test]
    fn whenever_the_ring_tempts_you() {
        // Nazgûl ([ring-tempts]).
        let a = trees_of(
            "Creature",
            "Whenever the Ring tempts you, put a +1/+1 counter on each Wraith you control.",
        );
        assert!(a.contains("trigger: When(RingTempts(You))"), "{a}");
        // Near miss: another player tempted is not read.
        let b = trees_of(
            "Creature",
            "Whenever the Ring tempts an opponent, put a +1/+1 counter on each Wraith you control.",
        );
        assert!(!b.contains("RingTempts"), "{b}");
    }

    #[test]
    fn cast_either_target() {
        // Finale of Promise ([cast-either-target], [those-spells-cast]).
        let a = trees_of("Sorcery", "You may cast up to one target instant card and/or up to one target sorcery card from your graveyard each with mana value X or less without paying their mana costs. If a spell cast this way would be put into your graveyard, exile it instead. If X is 10 or more, copy each of those spells twice. You may choose new targets for the copies.");
        assert_eq!(
            a.matches("May { who: You, then: [Cast { verb: Cast")
                .count(),
            2,
            "{a}"
        );
        assert_eq!(
            a.matches(
                "posts: [In(Graveyard(You)), With(Compare { stat: ManaValue, op: Le, value: X })]"
            )
            .count(),
            2,
            "{a}"
        );
        assert!(a.contains("Copy { what: Objects { quant: Each, filter: Filter { alts: [], kind: Some(Spell), posts: [Marked(Cast)]"), "{a}");
        // Near miss: a second target that isn't up to one is no pair of
        // options.
        let b = trees_of("Sorcery", "You may cast up to one target instant card and/or up to two target sorcery cards from your graveyard without paying their mana costs.");
        assert!(!b.contains("Cast {"), "{b}");
        // Near miss: "those spells" with no spell cast this way said before
        // is the earlier noun, not the cast ones.
        let c = trees_of(
            "Sorcery",
            "You may cast target instant card. Copy each of those spells.",
        );
        assert!(!c.contains("Marked(Cast)"), "{c}");
    }

    #[test]
    fn plural_kinds_and_or() {
        // Circuitous Route, Battle for Bretagard, Boltbender ([kinds-and-or]).
        let a = trees_of("Sorcery", "Search your library for up to two basic land cards and/or Gate cards, put them onto the battlefield tapped, then shuffle.");
        // The same noun twice is one filter's alts ([spells-and-spells]).
        assert!(a.contains("quant: UpTo(N(2)), filter: Filter { alts: [[Supertype(\"basic\"), Type(\"land\")], [Subtype(\"gate\")]], kind: Some(Card), posts: [], or: None"), "{a}");
        let b = trees_of("Saga", "III — Choose any number of artifact tokens and/or creature tokens you control with different names. For each of them, create a token that's a copy of it.");
        // "with different names" limits the whole set, both groups.
        assert_eq!(b.matches("DifferentNames").count(), 1, "{b}");
        assert!(b.contains("alts: [[Type(\"artifact\")], [Type(\"creature\")]], kind: Some(Token), posts: [Controller(You), DifferentNames], or: None"), "{b}");
        // Near miss: two nouns ("tokens and/or cards") stay two kinds.
        let e = trees_of("Sorcery", "Return up to two artifact tokens and/or creature cards you control to their owner's hand.");
        assert!(
            e.contains("or: Some(Filter { alts: [[Type(\"creature\")]], kind: Some(Card)"),
            "{e}"
        );
        let c = trees_of("Creature", "When this creature is turned face up, you may choose new targets for any number of other spells and/or abilities.");
        assert_eq!(c.matches("alts: [[State(Other)]]").count(), 2, "{c}");
        // Near miss: "a land card and/or a Gate card" is one of each, never
        // one card of either kind.
        let d = trees_of("Sorcery", "Search your library for a basic land card and/or a Gate card, reveal them, put them into your hand, then shuffle.");
        assert!(!d.contains("or: Some(Filter"), "{d}");
    }

    #[test]
    fn put_one_of_each() {
        // Kiora, Master of the Depths; Michelangelo ([put-one-of-each]).
        let a = trees_of("Sorcery", "Reveal the top four cards of your library. You may put a creature card and/or a land card from among them into your hand. Put the rest into your graveyard.");
        assert_eq!(
            a.matches("Move { what: Objects { quant: UpTo(N(1))")
                .count(),
            2,
            "{a}"
        );
        assert_eq!(
            a.matches("kind: Some(Card), posts: [FromAmong(").count(),
            2,
            "{a}"
        );
        let b = trees_of("Creature", "Whenever Some Card deals combat damage to a player, you may put a creature card and/or a land card from your hand onto the battlefield.");
        assert_eq!(b.matches("posts: [In(Hand(You))]").count(), 2, "{b}");
        // Near miss: "up to two" said of the second is no card of each kind.
        let c = trees_of("Sorcery", "Reveal the top four cards of your library. You may put a creature card and/or up to two land cards from among them into your hand. Put the rest into your graveyard.");
        assert!(
            !c.contains("Move { what: Objects { quant: UpTo(N(1))"),
            "{c}"
        );
    }

    #[test]
    fn for_each_life_point_this_turn() {
        // Neheb, the Eternal; Rakdos, Lord of Riots ([for-each-life-point]).
        let a = trees_of("Creature", "At the beginning of each of your postcombat main phases, add {R} for each 1 life your opponents have lost this turn.");
        assert!(
            a.contains("Repeat { times: LifeLostThisTurn(EachOpponent), then: [AddMana("),
            "{a}"
        );
        let b = trees_of("Creature", "Creature spells you cast cost {1} less to cast for each 1 life your opponents have lost this turn.");
        assert!(b.contains("per: LifeLostThisTurn(EachOpponent)"), "{b}");
        // Near miss: with no "this turn" the life is no count of the turn's.
        let c = trees_of("Creature", "At the beginning of each of your postcombat main phases, add {R} for each 1 life your opponents have lost.");
        assert!(!c.contains("LifeLostThisTurn"), "{c}");
    }

    #[test]
    fn you_attack_a_player() {
        // Horizon Explorer, Soaring Lightbringer, Akiri ([you-attack-a-player]).
        let a = trees_of("Creature", "Whenever you attack a player, create a 1/1 white Glimmer enchantment creature token that's tapped and attacking that player.");
        assert!(
            a.contains("trigger: When(PlayerAttacks { who: You, at: [Player(APlayer)] })"),
            "{a}"
        );
        assert!(a.contains("attacking: Some(Player(That))"), "{a}");
        let b = trees_of(
            "Creature",
            "Whenever you attack a player with one or more equipped creatures, draw a card.",
        );
        assert!(b.contains("AttacksWith { who: You"), "{b}");
        assert!(b.contains("at: Some(Player(APlayer))"), "{b}");
        let c = trees_of("Creature", "Whenever you attack, draw a card.");
        assert!(c.contains("trigger: When(YouAttack)"), "{c}");
        // Near miss: a creature can't be attacked (CR 508.1b).
        let d = trees_of("Creature", "Whenever you attack a creature, draw a card.");
        assert!(!d.contains("PlayerAttacks"), "{d}");
    }

    #[test]
    fn an_opponent_attacks_is_the_player_attacking() {
        // Emberwilde Captain, Mila, Cunning Rhetoric ([player-attacks]):
        // the attacker is the player, never an attacking object.
        let a = trees_of(
            "Creature",
            "Whenever an opponent attacks you while you're the monarch, draw a card.",
        );
        assert!(
            a.contains(
                "event: PlayerAttacks { who: AnOpponent, at: [Player(You)] }, cond: IsMonarch(You)"
            ),
            "{a}"
        );
        let b = trees_of(
            "Creature",
            "Whenever an opponent attacks you and/or one or more planeswalkers you control, draw a card.",
        );
        assert!(
            b.contains("PlayerAttacks { who: AnOpponent, at: [Player(You), Objects("),
            "{b}"
        );
        assert!(!b.contains("AttacksAnyOf"), "{b}");
        // Near miss: a creature can't be attacked (CR 508.1b), so "attacks a
        // creature you control while …" is not a player's attack.
        let c = trees_of(
            "Creature",
            "Whenever an opponent attacks a creature you control while you're the monarch, draw a card.",
        );
        assert!(!c.contains("PlayerAttacks"), "{c}");
    }

    #[test]
    fn excess_damage_this_way() {
        // Goblin Negotiation, Orbital Plunge, Bolg of the North ([excess-damage]).
        let a = trees_of("Sorcery", "Some Card deals X damage to target creature. Create a number of 1/1 red Goblin creature tokens equal to the amount of excess damage dealt to that creature this way.");
        assert!(
            a.contains("n: ExcessDamage(Some(Objects { quant: Bound(0)"),
            "{a}"
        );
        let b = trees_of("Sorcery", "Some Card deals 6 damage to target creature. If excess damage was dealt this way, create a Lander token.");
        assert!(b.contains("cond: ExcessDamageDealt(None)"), "{b}");
        let c = trees_of("Creature", "When Some Card enters, you may sacrifice another creature. When you do, Some Card deals damage equal to that creature's power to another target creature. If excess damage was dealt this way, amass Goblins X, where X is that excess damage.");
        assert!(c.contains("WhenYouDo([Damage"), "{c}");
        assert!(
            !c.contains("})]), If { order: Leading, cond: ExcessDamageDealt"),
            "{c}"
        );
        assert!(c.contains("x: ExcessDamage(None)"), "{c}");
        // Near miss: excess damage dealt this turn is no damage of this
        // ability's.
        let d = trees_of("Sorcery", "Some Card deals 6 damage to target creature. If excess damage was dealt this turn, create a Lander token.");
        assert!(!d.contains("ExcessDamageDealt"), "{d}");
    }

    #[test]
    fn ability_of_a_source() {
        // Harsh Mentor, Immolation Shaman ([ability-of]).
        let a = trees_of("Creature", "Whenever an opponent activates an ability of an artifact, creature, or land that isn't a mana ability, this creature deals 1 damage to that player.");
        assert!(a.contains("posts: [AbilityOf(Objects { quant: One, filter: Filter { alts: [[Type(\"artifact\")], [Type(\"creature\")], [Type(\"land\")]], kind: None, posts: [], or: None } }), Not(ThatIs("), "{a}");
        let b = trees_of("Creature", "Whenever an opponent activates an ability of an artifact, creature, or land on the battlefield, if it isn't a mana ability, this creature deals 2 damage to that player.");
        assert!(b.contains("AbilityOf(Objects { quant: One, filter: Filter { alts: [[Type(\"artifact\")], [Type(\"creature\")], [Type(\"land\")]], kind: None, posts: [In(Battlefield)]"), "{b}");
        // Near miss: "of" after another noun is no ability's source.
        let c = trees_of("Creature", "Whenever an opponent casts a spell of an artifact, this creature deals 1 damage to that player.");
        assert!(!c.contains("AbilityOf"), "{c}");
    }

    #[test]
    fn same_name_as_a_described_object() {
        // Godsend, Dragonlord Kolaghan ([same-name-as-a]).
        let a = trees_of(
            "Artifact",
            "Your opponents can't cast spells with the same name as a card exiled with Some Card.",
        );
        assert!(a.contains("SameNameAs(Objects { quant: One, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith("), "{a}");
        let b = trees_of("Creature", "Whenever an opponent casts a creature or planeswalker spell with the same name as a card in their graveyard, that player loses 10 life.");
        assert!(b.contains("SameNameAs(Objects { quant: One, filter: Filter { alts: [], kind: Some(Card), posts: [In(Graveyard(That))]"), "{b}");
        // Near miss: a target is never chosen inside a filter.
        let c = trees_of("Sorcery", "Search your library for a card with the same name as target card in a graveyard, reveal it, put it into your hand, then shuffle.");
        assert!(!c.contains("SameNameAs(Objects { quant: Target"), "{c}");
    }

    #[test]
    fn the_player_with_the_most_life() {
        // Preacher of the Schism ([most-life]).
        let a = trees_of("Creature", "Whenever this creature attacks the player with the most life or tied for most life, create a 1/1 white Vampire creature token with lifelink.");
        assert!(a.contains("to: [Player(Who { who: APlayer, posts: [Greatest { stat: Life, or_tied: true }] })]"), "{a}");
        let b = trees_of("Creature", "Whenever this creature attacks while you have the most life or are tied for most life, you draw a card and you lose 1 life.");
        assert!(
            b.contains("cond: HasMost { who: You, what: Life, or_tied: true }"),
            "{b}"
        );
        // Near miss: the most of something else is not read.
        let c = trees_of("Creature", "Whenever this creature attacks the player with the most cards in hand, create a 1/1 white Vampire creature token with lifelink.");
        assert!(!c.contains("Greatest"), "{c}");
        let d = trees_of(
            "Creature",
            "Whenever this creature attacks while an opponent has the most life, you draw a card.",
        );
        assert!(!d.contains("HasMost"), "{d}");
    }

    #[test]
    fn player_has_exactly() {
        // Near-Death Experience, Magus of the Library ([has-exactly]).
        let a = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, if you have exactly 1 life, you win the game.",
        );
        assert!(
            a.contains("PlayerHas { who: You, op: Eq, n: 1, what: Life }"),
            "{a}"
        );
        let b = trees_of(
            "Creature",
            "{T}: Draw a card. Activate only if you have exactly seven cards in hand.",
        );
        assert!(
            b.contains("PlayerHas { who: You, op: Eq, n: 7, what: CardsInHand }"),
            "{b}"
        );
        // Near miss: "exactly" with no number said is no count.
        let c = trees_of("Enchantment", "At the beginning of your upkeep, if you have exactly as much life as an opponent, you win the game.");
        assert!(!c.contains("PlayerHas {"), "{c}");
    }

    #[test]
    fn evidence_collected() {
        // Crimestopper Sprite, Deadly Cover-Up ([evidence-collected]).
        let a = trees_of("Creature", "As an additional cost to cast this spell, you may collect evidence 6.\nWhen this creature enters, tap target creature. If evidence was collected, put a stun counter on it.");
        assert!(
            a.contains("If { order: Leading, cond: EvidenceCollected"),
            "{a}"
        );
        let b = trees_of("Sorcery", "As an additional cost to cast this spell, you may collect evidence 6.\nDestroy all creatures. If evidence was collected, exile a card from an opponent's graveyard. Then search its owner's graveyard, hand, and library for any number of cards with that name and exile them.");
        assert!(
            b.contains("If { order: Leading, cond: EvidenceCollected, then: [With"),
            "{b}"
        );
        assert!(
            !b.contains("}] }, With { bind: [Objects { quant: AnyNumber"),
            "{b}"
        );
        // Near miss: "no evidence" is not read as evidence collected.
        let c = trees_of(
            "Creature",
            "When this creature enters, if no evidence was collected, draw a card.",
        );
        assert!(!c.contains("EvidenceCollected"), "{c}");
    }

    #[test]
    fn would_deal_combat_damage() {
        // Charging Tuskodon, Inquisitor's Flail, Weeping Angel, Impulsive
        // Maneuvers ([combat-damage-would], [owner-shuffles-it]).
        let a = trees_of("Creature", "If this creature would deal combat damage to a player, it deals double that damage to that player instead.");
        assert!(
            a.contains("Replacement { event: DealsCombatDamageToPlayer("),
            "{a}"
        );
        let b = trees_of(
            "Artifact",
            "If equipped creature would deal combat damage, it deals double that damage instead.",
        );
        assert!(b.contains("event: DealsCombatDamage("), "{b}");
        let c = trees_of("Creature", "If this creature would deal combat damage to a creature, prevent that damage and that creature's owner shuffles it into their library.");
        assert!(c.contains("ShuffleInto { who: OwnerOf(Objects { quant: Bound(0), filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [], or: None } }), what: Objects { quant: Bound(0)"), "{c}");
        let d = trees_of("Enchantment", "Whenever a creature attacks, flip a coin. If you win the flip, the next time that creature would deal combat damage this turn, it deals double that damage instead. If you lose the flip, the next time that creature would deal combat damage this turn, prevent that damage.");
        assert!(
            d.contains("If { order: Leading, cond: WonFlip(true), then: [NextTime"),
            "{d}"
        );
        // Near miss: "would deal combat damage" with no "to" before a
        // recipient is the bare event, never a recipient read from what
        // follows.
        let e = trees_of("Creature", "If this creature would deal combat damage this turn to a player, it deals double that damage instead.");
        assert!(!e.contains("DealsCombatDamageTo"), "{e}");
    }

    #[test]
    fn with_that_spells_mana_value() {
        // Celestial Kirin ([with-its-stat]).
        let a = trees_of("Creature", "Whenever you cast a Spirit or Arcane spell, destroy all permanents with that spell's mana value.");
        assert!(a.contains("posts: [With(Compare { stat: ManaValue, op: Eq, value: ManaValueOf(Objects { quant: Bound(0)"), "{a}");
        // Near miss: another stat said this way is not read.
        let b = trees_of("Creature", "Whenever you cast a Spirit or Arcane spell, destroy all creatures with that spell's power.");
        assert!(!b.contains("value: PowerOf"), "{b}");
    }

    #[test]
    fn mana_cost_reduced_by_generic_mana() {
        // Dream Devourer, Flash ([keyword-cost-reduced]).
        let a = trees_of("Creature", "Each nonland card in your hand without foretell has foretell. Its foretell cost is equal to its mana cost reduced by {2}.");
        assert!(
            a.contains("cost: [ManaCostLess { of: Objects { quant: Itself"),
            "{a}"
        );
        assert!(a.contains("less: Mana([\"2\"])"), "{a}");
        let b = trees_of("Sorcery", "You may put a creature card from your hand onto the battlefield. If you do, sacrifice it unless you pay its mana cost reduced by {2}.");
        assert!(
            b.contains("cost: [ManaCostLess { of: Objects { quant: Bound(0)"),
            "{b}"
        );
        // Near miss: a reduction by colored mana is no generic reduction.
        let c = trees_of("Creature", "Each nonland card in your hand without foretell has foretell. Its foretell cost is equal to its mana cost reduced by {W}.");
        assert!(!c.contains("ManaCostLess"), "{c}");
    }

    #[test]
    fn protection_from_a_player_names_the_player() {
        // True-Name Nemesis ([protection-from-player]).
        let a = trees_of(
            "Creature",
            "This creature has protection from the chosen player.",
        );
        assert!(a.contains("param: Some(Player(Chosen))"), "{a}");
        // Near miss: "the chosen creatures" are objects, not a player.
        let b = trees_of(
            "Creature",
            "This creature has protection from the chosen creatures.",
        );
        assert!(b.contains("param: Some(Objects("), "{b}");
    }

    #[test]
    fn each_opponent_who_does_took_the_offer() {
        // Tempting Contract ([who-does]).
        let a = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, each opponent may create a Treasure token. For each opponent who does, you create a Treasure token.",
        );
        assert!(a.contains("kind: Some(Opponent), posts: [WhoDoes]"), "{a}");
        // Near miss: "who does" with a verb after it is no "who does".
        let b = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, each opponent who does not control a creature draws a card.",
        );
        assert!(!b.contains("WhoDoes"), "{b}");
    }

    #[test]
    fn an_effect_lasts_until_end_of_combat() {
        // Murk Dwellers, Jade Statue ([until-end-of-combat]).
        let a = trees_of(
            "Creature — Beast",
            "Whenever this creature attacks and isn't blocked, it gets +2/+0 until end of combat.",
        );
        assert!(a.contains("dur: UntilEndOfCombat"), "{a}");
        // Near miss: "at end of combat" is a delayed step, not a duration.
        let b = trees_of(
            "Instant",
            "Destroy target blocking creature at end of combat.",
        );
        assert!(
            !b.contains("UntilEndOfCombat") && b.contains("EndOfCombat"),
            "{b}"
        );
    }

    #[test]
    fn the_next_draw_this_turn_is_replaced() {
        // Words of Worship, Words of Wilding ([next-time-draw]).
        let a = trees_of(
            "Enchantment",
            "{1}: The next time you would draw a card this turn, you gain 5 life instead.",
        );
        assert!(
            a.contains("NextTime { event: Draws(You), dur: ThisTurn, then: [GainLife { who: You, n: N(5) }] }"),
            "{a}"
        );
        // Near miss: with no "instead", nothing says the draw is replaced.
        let b = trees_of(
            "Enchantment",
            "{1}: The next time you would draw a card this turn, you gain 5 life.",
        );
        assert!(!b.contains("NextTime"), "{b}");
    }

    #[test]
    fn a_prevention_names_its_duration_between_recipient_and_source() {
        // Heavy Fog, Scarecrow ([prevent-duration-first]).
        let a = trees_of(
            "Instant",
            "Prevent all damage that would be dealt to you this turn by attacking creatures.",
        );
        assert!(
            a.contains("to: Some([Player(You)]), by: Some(Objects { quant: Plural, filter: Filter { alts: [[State(Attacking), Type(\"creature\")]]")
                && a.contains("dur: ThisTurn"),
            "{a}"
        );
        // Near miss: with no recipient said, a "by" after the duration is
        // not this arm's; the duration-first rule reads it.
        let b = trees_of(
            "Instant",
            "Prevent all damage that would be dealt this turn by attacking creatures.",
        );
        assert!(b.contains("to: None, by: Some("), "{b}");
    }

    #[test]
    fn all_damage_to_one_recipient_is_redirected_to_another() {
        // Pariah, Protector of the Crown ([damage-redirected]).
        let a = trees_of(
            "Enchantment — Aura",
            "All damage that would be dealt to you is dealt to enchanted creature instead.",
        );
        assert!(
            a.contains("Replacement { event: DealsDamageTo { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Source)")
                && a.contains("to: [Player(You)] }, instead: [RedirectDamage([Objects(Objects { quant: Enchanted"),
            "{a}"
        );
        let b = trees_of(
            "Creature — Human Knight",
            "All damage that would be dealt to you is dealt to this creature instead.",
        );
        assert!(
            b.contains("RedirectDamage([Objects(Objects { quant: SelfRef"),
            "{b}"
        );
        // The sources it covers (Veteran Bodyguard).
        let v = trees_of(
            "Creature — Human",
            "As long as this creature is untapped, all damage that would be dealt to you by unblocked creatures is dealt to this creature instead.",
        );
        assert!(
            v.contains("DealsDamageTo { what: Objects { quant: Plural")
                && v.contains("Unblocked")
                && v.contains("RedirectDamage("),
            "{v}"
        );
        // Near miss: a one-turn redirection (Bodyguard-style "this turn") is
        // an effect with a duration, not this static ([redirect-this-turn]).
        let c = trees_of(
            "Instant",
            "All damage that would be dealt to target creature this turn is dealt to you instead.",
        );
        assert!(
            !c.contains("Static(") && c.contains("During { dur: ThisTurn"),
            "{c}"
        );
    }

    #[test]
    fn cant_become_untapped_is_its_own_restriction() {
        // Frozen in Ice ([cant-become-untapped]).
        let f = trees_of(
            "Enchantment — Aura",
            "Enchanted creature loses all abilities and can't become untapped.",
        );
        assert!(f.contains("rule: CantBecomeUntapped"), "{f}");
        // Tapping is not untapping: "can't become tapped" is not this rule.
        let t = trees_of(
            "Enchantment — Aura",
            "Enchanted creature can't become tapped.",
        );
        assert!(!t.contains("CantBecomeUntapped"), "{t}");
    }

    #[test]
    fn any_player_controls_is_a_player() {
        // Knight of Grace ([any-player-controls]).
        let k = trees_of(
            "Creature — Human Knight",
            "This creature gets +1/+0 as long as any player controls a black permanent.",
        );
        assert!(k.contains("cond: PlayerControls(APlayer, "), "{k}");
        // Only "any player": "any opponent" is no player noun the rewrite
        // names, and stays unread.
        let o = trees_of(
            "Creature — Human Knight",
            "This creature gets +1/+0 as long as any opponent controls a black permanent.",
        );
        assert!(o.starts_with("[None"), "{o}");
    }

    #[test]
    fn keyword_cost_or_is_one_of_single_costs() {
        // Titania, Rugged Rumbler; Bloodthorn Flail ([keyword-cost-or]).
        let t = trees_of("Creature — Giant", "Ward—Discard a card or pay {2}.");
        assert!(t.contains("Cost([OneOf([Discard("), "{t}");
        // An alternative of several costs is ambiguous: which costs does
        // "or" join?
        let n = trees_of(
            "Creature — Giant",
            "Ward—Pay {2}, discard a card or pay 3 life.",
        );
        assert!(!n.contains("OneOf"), "{n}");
    }

    #[test]
    fn eminence_is_either_zone() {
        // Edgar Markov ([in-command-zone-or-battlefield]).
        let e = trees_of(
            "Legendary Creature — Vampire Knight",
            "Eminence — Whenever you cast another Vampire spell, if this creature is in the command zone or on the battlefield, create a 1/1 black Vampire creature token.",
        );
        assert!(
            e.contains("Or([In { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, zone: CommandZone }, In { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, zone: Battlefield }])"),
            "{e}"
        );
        // Near miss: another pair of zones is no eminence and is not read
        // by this arm.
        let n = trees_of(
            "Legendary Creature — Vampire Knight",
            "Whenever you cast another Vampire spell, if this creature is in the command zone or in your graveyard, create a 1/1 black Vampire creature token.",
        );
        assert!(!n.contains("zone: CommandZone }, In {"), "{n}");
    }

    #[test]
    fn unless_a_player_pays_life() {
        // Carnophage, Tyrannize ([unless-pay-life]).
        let c = trees_of(
            "Creature — Human Warrior",
            "At the beginning of your upkeep, tap this creature unless you pay 1 life.",
        );
        assert!(c.contains("who: You, cost: [PayLife(N(1))] }"), "{c}");
        let t = trees_of(
            "Sorcery",
            "Target player discards their hand unless they pay 7 life.",
        );
        assert!(t.contains("cost: [PayLife(N(7))] }"), "{t}");
        // Near miss: "N life for each …" is a payment per object, which
        // the arm refuses (it fails with the "for" check dropped).
        let h = trees_of(
            "Sorcery",
            "Destroy target creature unless its controller pays 1 life for each creature they control.",
        );
        assert!(!h.contains("PayLife(N(1))"), "{h}");
    }

    #[test]
    fn counter_unless_that_player_pays_life() {
        // Parnesse, the Subtle Brush ([counter-unless-life]).
        let m = trees_of(
            "Legendary Creature — Human Wizard",
            "Whenever you or a permanent you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless that player pays 4 life.",
        );
        assert!(m.contains("unless: Some((That, [PayLife(N(4))]))"), "{m}");
        // Near miss: "life" must follow the amount; "pays 4 mana" is no
        // life payment.
        let n = trees_of(
            "Legendary Creature — Human Wizard",
            "Whenever you or a permanent you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless that player pays 4 mana.",
        );
        assert!(!n.contains("PayLife"), "{n}");
    }

    #[test]
    fn you_or_a_permanent_targeted_is_two_events() {
        // Unsettled Mariner, Amulet of Safekeeping ([you-or-permanent-targeted]).
        let m = trees_of(
            "Creature — Shapeshifter",
            "Whenever you or a permanent you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless its controller pays {1}.",
        );
        assert!(
            m.contains("When(Or([PlayerBecomesTarget { who: You, of: Some(")
                && m.contains("BecomesTarget { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Permanent)"),
            "{m}"
        );
        // The countered thing is the spell or ability, never the permanent.
        assert!(
            m.contains("Counter { what: Objects { quant: Bounds("),
            "{m}"
        );
        let a = trees_of(
            "Artifact",
            "Whenever you become the target of a spell, you may untap this artifact.",
        );
        assert!(
            a.contains("When(PlayerBecomesTarget { who: You, of: Some("),
            "{a}"
        );
        // Leyline of Combustion's "you and/or at least one permanent"
        // triggers once a spell, so it is not two events.
        let l = trees_of(
            "Enchantment",
            "Whenever you and/or a permanent you control becomes the target of a spell or ability an opponent controls, this enchantment deals 2 damage to that player.",
        );
        assert!(l.starts_with("[None"), "{l}");
        // Loki: "a player or permanent" is the same two events, one
        // article over both.
        let k = trees_of(
            "Legendary Creature — God",
            "Whenever a player or permanent becomes the target of an ability you control, draw a card.",
        );
        assert!(
            k.contains("When(Or([PlayerBecomesTarget { who: APlayer, of: Some(")
                && k.contains("BecomesTarget { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Permanent)"),
            "{k}"
        );
        // A second player noun is no object: it stays off the pair.
        let q = trees_of(
            "Legendary Creature — God",
            "Whenever a player or opponent becomes the target of an ability you control, draw a card.",
        );
        assert!(!q.contains("PlayerBecomesTarget { who: APlayer"), "{q}");
    }

    #[test]
    fn you_are_dealt_damage_once_per_damage_event() {
        // Sun Droplet, Swarmborn Giant ([dealt-damage-player]).
        let a = trees_of(
            "Artifact",
            "Whenever you're dealt damage, put that many charge counters on this artifact.",
        );
        assert!(
            a.contains("When(PlayerDealtDamage { who: You, damage: Any })"),
            "{a}"
        );
        let b = trees_of(
            "Creature — Giant",
            "When you're dealt combat damage, sacrifice this creature.",
        );
        assert!(
            b.contains("When(PlayerDealtDamage { who: You, damage: Combat })"),
            "{b}"
        );
        // Azor's Elocutors' "a source deals damage to you" stays one
        // event per source.
        let e = trees_of(
            "Creature — Human Advisor",
            "Whenever a source deals damage to you, remove a filibuster counter from this creature.",
        );
        assert!(
            e.contains("When(DealsDamageTo {") && !e.contains("PlayerDealtDamage"),
            "{e}"
        );
        // "noncombat" is kept, never dropped (Chandra's Spitfire).
        let c = trees_of(
            "Creature — Elemental",
            "Whenever an opponent is dealt noncombat damage, this creature gets +3/+0 until end of turn.",
        );
        assert!(
            c.contains("When(PlayerDealtDamage { who: AnOpponent, damage: Noncombat })"),
            "{c}"
        );
        // Past forms: "was dealt" and "has been dealt" this turn (Skarrgan
        // Firebird, Grim Repriser).
        let s = trees_of(
            "Creature — Phoenix",
            "{R}{R}{R}: Return this card from your graveyard to your hand. Activate only if an opponent was dealt damage this turn.",
        );
        assert!(
            s.contains("DidThisTurn(PlayerDealtDamage { who: AnOpponent, damage: Any })"),
            "{s}"
        );
        // Near miss: an amount of damage (Boarded Window's "4 or more")
        // is no kind of damage.
        let bw = trees_of(
            "Artifact",
            "At the beginning of each end step, if an opponent was dealt 4 or more damage this turn, exile this artifact.",
        );
        assert!(!bw.contains("PlayerDealtDamage"), "{bw}");
        // Another player is the same event (War Elemental, Grievous Wound).
        let w = trees_of(
            "Creature — Elemental",
            "Whenever an opponent is dealt damage, put that many +1/+1 counters on this creature.",
        );
        assert!(
            w.contains("When(PlayerDealtDamage { who: AnOpponent, damage: Any })"),
            "{w}"
        );
        let g = trees_of(
            "Enchantment — Aura Curse",
            "Whenever enchanted player is dealt damage, they lose half their life, rounded up.",
        );
        assert!(
            g.contains("When(PlayerDealtDamage { who: Enchanted, damage: Any })"),
            "{g}"
        );
        // Near miss: a permanent described by its controller is no player.
        let n = trees_of(
            "Enchantment",
            "Whenever a creature an opponent controls is dealt damage, you gain 1 life.",
        );
        assert!(
            n.contains("IsDealtDamage(") && !n.contains("PlayerDealtDamage"),
            "{n}"
        );
    }

    #[test]
    fn a_permanent_tapped_for_mana_produces_something_else_instead() {
        // Nyxbloom Ancient, Infernal Darkness, Deep Water ([produces-instead]).
        let a = read_bound(
            "Creature — Elemental",
            "If you tap a permanent for mana, it produces three times as much of that mana instead.",
        );
        assert!(
            a.contains("Replacement { event: TapsForMana { who: You")
                && a.contains("ProducesInstead { what: Objects { quant: Bound(0)")
                && a.contains("mana: TimesAsMuch(3)"),
            "{a}"
        );
        let b = trees_of(
            "Enchantment",
            "If a land is tapped for mana, it produces {B} instead of any other type.",
        );
        assert!(
            b.contains("event: TappedForMana(") && b.contains("mana: AllOfType(Color(Black))"),
            "{b}"
        );
        let c = trees_of(
            "Instant",
            "Until end of turn, if you tap a land you control for mana, it produces {U} instead of any other type.",
        );
        assert!(
            c.contains("Replacement { event: TapsForMana") && c.contains("AllOfType(Color(Blue))"),
            "{c}"
        );
        // Near miss: "instead of white mana" names one type it replaces, not
        // every other type.
        let d = trees_of(
            "Creature — Gnome",
            "{T}: If target Plains is tapped for mana, it produces colorless mana instead of white mana.",
        );
        assert!(!d.contains("ProducesInstead"), "{d}");
    }

    #[test]
    fn prevent_some_of_that_damage() {
        // The Spheres, Shield of the Avatar ([prevent-some-of-that-damage]).
        let a = trees_of(
            "Artifact",
            "If a red source would deal damage to you, prevent 2 of that damage.",
        );
        assert!(a.contains("instead: [PreventOfThatDamage(N(2))]"), "{a}");
        let b = trees_of(
            "Artifact — Equipment",
            "If a source would deal damage to equipped creature, prevent X of that damage, where X is the number of creatures you control.",
        );
        assert!(b.contains("PreventOfThatDamage(X)"), "{b}");
        // Near miss: "all of that damage" is no amount; it is not read as
        // some of it.
        let c = trees_of(
            "Artifact",
            "If a red source would deal damage to you, prevent all of that damage.",
        );
        assert!(!c.contains("PreventOfThatDamage"), "{c}");
    }

    #[test]
    fn damage_that_would_remove_every_loyalty_counter_leaves_one() {
        // Deification ([all-counters-removed-by-damage]).
        let a = read_bound(
            "Enchantment",
            "As long as you control a creature, if damage dealt to a planeswalker you control of the chosen type would result in all loyalty counters on it being removed, instead all but one of those counters are removed.",
        );
        assert!(
            a.contains("Replacement { event: DamageRemovesAllCounters { to: Objects { quant: Introduced(0)")
                && a.contains("RemoveCounters { n: Minus(ThatMany, N(1)), kind: \"loyalty\", from: Objects { quant: Bound(0)"),
            "{a}"
        );
        // Near miss: another replacement for the same event is not "all but
        // one".
        let b = trees_of(
            "Enchantment",
            "If damage dealt to a planeswalker you control would result in all loyalty counters on it being removed, instead half of those counters are removed.",
        );
        assert!(!b.contains("Minus(ThatMany, N(1))"), "{b}");
    }

    #[test]
    fn you_have_completed_a_dungeon() {
        // Nadaar, Selfless Paladin ([completed-dungeon]).
        let a = trees_of(
            "Creature — Dragon Knight",
            "Other creatures you control get +1/+1 as long as you've completed a dungeon.",
        );
        assert!(a.contains("CompletedDungeon(You)"), "{a}");
        // Near miss: one named dungeon is not any dungeon.
        let b = trees_of(
            "Creature — Zombie Wizard",
            "When this creature enters, if you've completed Tomb of Annihilation, draw a card.",
        );
        assert!(!b.contains("CompletedDungeon"), "{b}");
    }

    #[test]
    fn a_player_has_the_initiative() {
        // Feywild Caretaker ([has-initiative]).
        let a = trees_of(
            "Creature — Gnome",
            "At the beginning of your end step, if you have the initiative, put a +1/+1 counter on this creature.",
        );
        assert!(a.contains("HasInitiative(You)"), "{a}");
        // Near miss: taking it is an action, not a condition.
        let b = trees_of(
            "Creature — Gnome",
            "At the beginning of your end step, if you take the initiative, put a +1/+1 counter on this creature.",
        );
        assert!(!b.contains("HasInitiative"), "{b}");
    }

    #[test]
    fn removing_all_counters_of_a_kind_is_a_cost() {
        // Torture Chamber ([remove-all-counters-cost]).
        let a = trees_of(
            "Artifact",
            "{1}, {T}, Remove all pain counters from this artifact: It deals damage to target creature equal to the number of pain counters removed this way.",
        );
        assert!(
            a.contains("RemoveAllCountersOf { kind: \"pain\", from: Objects { quant: SelfRef"),
            "{a}"
        );
        // Near miss: counters of no kind name nothing for the cost to take.
        let b = trees_of(
            "Artifact",
            "{1}, {T}, Remove all counters from this artifact: You gain 1 life.",
        );
        assert!(!b.contains("RemoveAllCountersOf"), "{b}");
        // Sage of Hours ([for-each-n]): once per whole group of five.
        let c = trees_of(
            "Creature — Human Wizard",
            "Remove all +1/+1 counters from this creature: For each five counters removed this way, take an extra turn after this one.",
        );
        assert!(
            c.contains("Repeat { times: Every { n: 5, of: Objects { quant: Plural"),
            "{c}"
        );
        // Near miss: "for each counter" is once per counter, no group.
        let d = trees_of(
            "Creature — Human Wizard",
            "Remove all +1/+1 counters from this creature: For each counter removed this way, draw a card.",
        );
        assert!(!d.contains("Every {"), "{d}");
    }

    #[test]
    fn it_was_bargained_is_the_cards_own_spell() {
        // Troublemaker Ouphe, Hamlet Glutton ([bargained]).
        let a = trees_of(
            "Creature — Faerie",
            "When this creature enters, if it was bargained, exile target artifact or enchantment an opponent controls.",
        );
        assert!(
            a.contains("InterveningIf(When(Enters { what: Objects { quant: SelfRef")
                && a.contains("WasBargained"),
            "{a}"
        );
        let b = trees_of(
            "Creature — Giant",
            "This spell costs {2} less to cast if it's bargained.",
        );
        assert!(b.contains("cond: WasBargained"), "{b}");
        // Near miss: another spell's bargain is no condition on this one.
        let c = trees_of(
            "Creature — Faerie",
            "Whenever you cast a spell, if that spell was bargained, draw a card.",
        );
        assert!(!c.contains("WasBargained"), "{c}");
    }

    #[test]
    fn those_cards_a_paragraph_after_two_targets_are_both() {
        // Once and Future ([listed-objects]).
        let a = read_bound(
            "Instant",
            "Return target card from your graveyard to your hand. Put up to one other target card from your graveyard on top of your library. Exile Some Card.\nAdamant — If at least three green mana was spent to cast this spell, instead return those cards to your hand and exile Some Card.",
        );
        assert!(
            a.contains("Move { what: Objects { quant: Bounds([LinkedBound { line: 0, binder: 0 }, LinkedBound { line: 0, binder: 1 }]), filter: Filter { alts: [], kind: Some(Card)"),
            "{a}"
        );
        // Near miss: one target before is no list; "those cards" is it.
        let b = read_bound(
            "Instant",
            "Return target card from your graveyard to your hand. Exile Some Card.\nAdamant — If at least three green mana was spent to cast this spell, instead return those cards to your hand and exile Some Card.",
        );
        assert!(
            !b.contains("Bounds(") && b.contains("LinkedBound { line: 0, binder: 0 }"),
            "{b}"
        );
    }

    #[test]
    fn a_spell_cast_this_way_is_a_delayed_trigger_binding_its_own_spell() {
        // The Ruinous Powers ([cast-this-way-delayed]).
        let a = read_bound(
            "Sorcery",
            "Exile the top card of target opponent's library. Until end of turn, you may play that card. When you cast a spell this way, its owner loses life equal to its mana value.",
        );
        assert!(
            a.contains("DelayedWhen { event: Casts { who: You, what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Spell), posts: [Marked(Cast)]")
                && a.contains("LoseLife { who: OwnerOf(Objects { quant: Bound(0) /* trigger */"),
            "{a}"
        );
        // Near miss: what the ability's own words did is reflexive.
        let b = read_bound(
            "Sorcery",
            "Exile the top card of target opponent's library. When a creature card is exiled this way, you gain 2 life.",
        );
        assert!(b.contains("WhenThisWay {") && !b.contains("Delayed"), "{b}");
    }

    #[test]
    fn a_card_entering_this_way_after_an_exile_until_leaves_is_a_delayed_trigger() {
        // Lagrella, the Magpie ([enters-this-way-delayed]).
        let a = read_bound(
            "Legendary Creature — Human Wizard",
            "When this creature enters, exile any number of other target creatures controlled by different players until this creature leaves the battlefield. When an exiled card enters under your control this way, put two +1/+1 counters on it.",
        );
        assert!(
            a.contains("DelayedWhen { event: Enters { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Card), posts: [Marked(Exiled)]")
                && a.contains("on: Objects { quant: Bound(0), filter")
                && !a.contains("WhenThisWay")
                && !a.contains("With {"),
            "{a}"
        );
        // Near miss: the same "enters … this way" after a return the
        // ability's own words make is reflexive.
        let b = read_bound(
            "Sorcery",
            "Return target creature card from your graveyard to the battlefield. When a creature enters under your control this way, you gain 2 life.",
        );
        assert!(b.contains("WhenThisWay {") && !b.contains("Delayed"), "{b}");
    }

    #[test]
    fn a_player_holds_counters_of_a_kind() {
        // Corrupted ([player-has-counters]).
        let a = trees_of(
            "Artifact Creature — Phyrexian Bird",
            "As long as an opponent has three or more poison counters, this creature has double strike.",
        );
        assert!(
            a.contains("PlayerHas { who: AnOpponent, op: Ge, n: 3, what: Counters(\"poison\") }"),
            "{a}"
        );
        // Near miss: counters of no kind are nothing a player is said to
        // hold.
        let b = trees_of(
            "Artifact Creature — Phyrexian Bird",
            "As long as an opponent has three or more counters, this creature has double strike.",
        );
        assert!(!b.contains("Counters("), "{b}");
    }

    #[test]
    fn doubling_each_kind_of_counter_is_a_double_of_no_one_kind() {
        // Ferrafor, Young Yew ([double-each-kind]).
        let a = trees_of(
            "Legendary Creature — Treefolk",
            "{T}: Double the number of each kind of counter on target creature.",
        );
        assert!(a.contains("DoubleCounters { kind: None, on:"), "{a}");
        // Near miss: "each counter" names no kind, and is not read as each
        // kind.
        let b = trees_of(
            "Legendary Creature — Treefolk",
            "{T}: Double the number of each counter on target creature.",
        );
        assert!(!b.contains("DoubleCounters"), "{b}");
    }

    #[test]
    fn a_mode_not_chosen_before_is_since_the_object_came_to_be() {
        // Demonic Pact ([not-chosen-mode]).
        let a = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, choose one that hasn't been chosen —\n• Draw two cards.\n• You lose the game.",
        );
        assert!(a.contains("choose: NotChosen(One, Ever)"), "{a}");
        let b = trees_of(
            "Legendary Creature — Human Pirate",
            "Whenever a Pirate you control attacks, choose one that hasn't been chosen this turn —\n• Create a Treasure token.\n• Draw a card.",
        );
        assert!(b.contains("choose: NotChosen(One, ThisTurn)"), "{b}");
        // Near miss: another span is no `Since`, and is not read as ever.
        let c = trees_of(
            "Enchantment",
            "At the beginning of your upkeep, choose one that hasn't been chosen this combat —\n• Draw two cards.\n• You lose the game.",
        );
        assert!(!c.contains("NotChosen"), "{c}");
    }

    #[test]
    fn a_rows_those_cards_are_what_the_rolls_modifier_counted() {
        // Revivify ([die-roll-add]).
        let a = read_bound(
            "Instant",
            "Roll a d20 and add the number of creature cards in your graveyard that were put there from the battlefield this turn.\n15+ | Return those cards from your graveyard to the battlefield.",
        );
        assert!(
            a.contains("add: Some(CountOf(Objects { quant: Introduced(0)")
                && a.contains("LinkedBound { line: 0, binder: 0 }")
                && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: a count in any other amount is a measure, which no
        // later "those cards" names.
        let b = read_bound(
            "Instant",
            "You gain life equal to the number of creature cards in your graveyard. Return those cards to your hand.",
        );
        assert!(
            !b.contains("CountOf(Objects { quant: Introduced") && b.contains("Unresolved"),
            "{b}"
        );
    }

    #[test]
    fn a_die_row_after_an_unparsed_row_still_reads_the_roll() {
        // Druid of the Emerald Grove: "9 or less" doesn't parse, and it is a
        // row, so the 20+ row's "those cards" are still the roll line's
        // found lands (CR 706.3a).
        let a = read_bound(
            "Creature — Dwarf Druid",
            "When this creature enters, search your library for up to two basic land cards and reveal them, then roll a d20.\n9 or less | Put those cards into your hand, then shuffle.\n20+ | Put those cards onto the battlefield tapped, then shuffle.",
        );
        assert!(
            a.contains("LinkedBound { line: 0, binder: 0 }") && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: a line that parses and is no row ends the roll, so a
        // row after it has nothing to read.
        let b = read_bound(
            "Creature — Dwarf Druid",
            "When this creature enters, search your library for up to two basic land cards and reveal them, then roll a d20.\n{T}: You gain 1 life.\n20+ | Put those cards onto the battlefield tapped, then shuffle.",
        );
        assert!(
            !b.contains("LinkedBound") && b.contains("Unresolved"),
            "{b}"
        );
    }

    #[test]
    fn what_a_static_replacement_finds_is_bound_inside_its_instead() {
        // Abundance: each replaced draw finds its own card, after its own
        // land/nonland choice ([replacement-instead-binds]).
        let a = read_bound(
            "Enchantment",
            "If you would draw a card, you may instead choose land or nonland and reveal cards from the top of your library until you reveal a card of the chosen kind. Put that card into your hand and put all other cards revealed this way on the bottom of your library in any order.",
        );
        assert!(
            a.starts_with("Static([Replacement")
                && a.contains("then: [Choose(LandOrNonland), With { bind: [/* revealed */ Objects { quant: One")
                && !a.contains("Let {"),
            "{a}"
        );
        // Unpredictable Cyclone: "the cycled card" is the event's card, which
        // the static fixes, not the card the replacement finds.
        let c = read_bound(
            "Enchantment",
            "If a cycling ability of another nonland card would cause you to draw a card, instead exile cards from the top of your library until you exile a card that shares a card type with the cycled card. You may cast that card without paying its mana cost. Then put the exiled cards that weren't cast this way on the bottom of your library in a random order.",
        );
        assert!(
            c.starts_with("Let {")
                && c.contains("instead: [With {")
                && c.contains("with: Some(Objects { quant: Bound(0) /* ")
                && !c.contains("Itself"),
            "{c}"
        );
        // Near miss: what "as this enters" exiles is no replacement's
        // `instead`, and stays the static's (since b102 nothing refers back
        // to it: "it enters" is the card, [as-enters-it-is-the-card]).
        let d = read_bound(
            "Creature — Human",
            "As this creature enters, exile up to two creature cards from your graveyard. It enters with three +1/+1 counters on it for each creature card exiled this way.",
        );
        assert!(
            d.starts_with("Static([AsEnters") && !d.contains("With {"),
            "{d}"
        );
    }

    #[test]
    fn a_target_inside_what_an_effect_binds_is_still_the_abilitys() {
        // Detention Sphere: the target is fixed as the trigger goes on the
        // stack, inside the exiled set the leave trigger returns.
        let a = read_bound(
            "Enchantment",
            "When this enchantment enters, you may exile target nonland permanent not named Some Card and all other permanents with the same name as that permanent.\nWhen this enchantment leaves the battlefield, return the exiled cards to the battlefield under their owner's control.",
        );
        assert!(
            a.contains("Not(Named(PrintedName(\"Some Card\")))")
                && a.contains("WithAllOthers(Objects { quant: Introduced(0) /* target */")
                && a.contains("SameNameAs(Objects { quant: Bound(0) /* target */")
                && a.contains("Move { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(")
                && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: "not named" before another card's name stays unread.
        let lines = read_face_unresolved(
            &Face {
                name: "Some Card",
                type_line: "Artifact",
                text: "{T}: Untap target permanent not named Island.",
            },
            "Some Card",
        );
        assert!(lines[0].parsed.is_err());
    }

    #[test]
    fn an_exiled_permanent_is_the_spell_cast_from_exile() {
        // Abstruse Appropriation: the permanent exiled is a card in exile
        // (CR 400.7), and "that spell" is that card cast.
        let a = read_bound(
            "Sorcery",
            "Exile target nonland permanent. You may cast that card for as long as it remains exiled, and you may spend colorless mana as though it were mana of any color to cast that spell.",
        );
        assert!(
            a.contains("Cast(Objects { quant: Bound(0) /* target */") && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: a permanent destroyed is no card in exile, so "that
        // spell" has nothing to be.
        let a = read_bound(
            "Sorcery",
            "Destroy target nonland permanent. You may cast that spell this turn.",
        );
        assert!(a.contains("Unresolved"), "{a}");
    }

    #[test]
    fn a_keyword_the_object_has_is_a_condition_and_each_pass_asks_it() {
        // [has-keyword]: Compleat Devotion.
        let a = read_bound(
            "Instant",
            "Target creature you control gets +2/+2 until end of turn. If that creature has toxic, draw a card.",
        );
        assert!(a.contains("posts: [WithKeyword(\"toxic\")]"), "{a}");
        // Near miss: "has" before a word that is no keyword is no keyword test.
        let a = read_bound(
            "Instant",
            "Target creature you control gets +2/+2 until end of turn. If that creature has counters, draw a card.",
        );
        assert!(!a.contains("WithKeyword"), "{a}");
        // [suspend-each]: The Parting of the Ways asks each exiled card.
        let a = read_bound(
            "Sorcery",
            "Exile the top five cards of your library. For each nonland card exiled this way, put a number of time counters on that card equal to its mana value. If it doesn't have suspend, it gains suspend.",
        );
        assert!(
            a.contains("kind: \"time\"")
                && a.contains("WithoutKeyword")
                && !a.contains("}] }, If {"),
            "{a}"
        );
        // Near miss: another keyword after the loop stays its own sentence.
        let a = read_bound(
            "Sorcery",
            "Exile the top five cards of your library. For each nonland card exiled this way, put a number of time counters on that card equal to its mana value. If it doesn't have flying, it gains flying until end of turn.",
        );
        assert!(a.contains("}] }, If {"), "{a}");
    }

    #[test]
    fn the_spell_you_cast_is_never_its_copy() {
        // [cast-not-copy]: Taigam exiles the spell cast, not the copy.
        let a = read_bound(
            "Legendary Creature — Human Monk",
            "Whenever you cast your second spell each turn, copy it, then exile the spell you cast with four time counters on it.",
        );
        assert!(
            a.contains("ExileWithCounters { what: Objects { quant: Bound(0) /* trigger */"),
            "{a}"
        );
        // Near miss: "the copied spell" is a spell said without "you cast",
        // and it is the copy.
        let a = read_bound(
            "Legendary Creature — Human Monk",
            "Whenever you cast your second spell each turn, copy it, then exile the copied spell with four time counters on it.",
        );
        assert!(
            a.contains("ExileWithCounters { what: Objects { quant: Bound(0) /* made */"),
            "{a}"
        );
    }

    #[test]
    fn damage_prevented_this_way_is_the_shields_rest() {
        let archon = read_bound("Creature — Archon", "{X}: Prevent the next X damage that would be dealt to you this turn. If damage is prevented this way, this creature deals that much damage to target player or planeswalker.");
        assert!(
            archon.contains("dur: ThisTurn, then: [Damage {")
                && archon.contains("n: DamagePrevented"),
            "{archon}"
        );
        assert!(!archon.contains("DamagePreventedThisWay"), "{archon}");
        // [shield-rest]: only "that much" damage is the damage prevented;
        // a fixed amount is the spell's own sentence.
        let two = read_bound("Instant", "Prevent the next 3 damage that would be dealt to target creature this turn. If damage is prevented this way, Some Card deals 2 damage to any target.");
        assert!(two.contains("cond: DamagePreventedThisWay"), "{two}");
        // Channel Harm: the option to deal that much is the rest's too.
        let harm = read_bound("Instant", "Prevent all damage that would be dealt to you this turn by sources you don't control. If damage is prevented this way, you may have Some Card deal that much damage to target creature.");
        assert!(
            harm.contains("dur: ThisTurn, then: [May { who: You, then: [Damage {")
                && harm.contains("n: DamagePrevented"),
            "{harm}"
        );
        assert!(!harm.contains("DamagePreventedThisWay"), "{harm}");
        // Near miss: an option that counts nothing prevented stays the
        // spell's own sentence.
        let draw = read_bound("Instant", "Prevent all damage that would be dealt to you this turn by sources you don't control. If damage is prevented this way, you may have Some Card deal 2 damage to target creature.");
        assert!(draw.contains("cond: DamagePreventedThisWay"), "{draw}");
    }

    #[test]
    fn target_opponent_may_draw_is_that_player() {
        let heretic = read_bound("Creature — Human Cleric", "{W}, {T}: Prevent the next 2 damage that would be dealt to target creature this turn. Target opponent may draw a card.");
        assert!(
            heretic.contains("May { who: TargetOpponent, then: [Draw { who: That"),
            "{heretic}"
        );
        // [may-subject]: a group that may is each of them, not "that player".
        let each = read_bound("Sorcery", "Each opponent may draw a card.");
        assert!(each.contains("Draw { who: EachOpponent"), "{each}");
    }

    #[test]
    fn each_flip_decides_for_its_own_creature() {
        let chance = read_bound("Instant", "For each blocking creature, flip a coin. If you win the flip, prevent all combat damage that would be dealt by that creature this turn.");
        assert!(
            chance.contains("then: [FlipCoin, If { order: Leading, cond: WonFlip(true)"),
            "{chance}"
        );
        // [flip-each]: only the flip's own result joins the loop.
        let other = read_bound(
            "Instant",
            "For each blocking creature, flip a coin. If you control a Wizard, draw a card.",
        );
        assert!(other.contains("then: [FlipCoin] }"), "{other}");
    }

    #[test]
    fn a_trailing_if_never_means_what_its_effect_makes() {
        let talent = read_bound("Enchantment — Class", "At the beginning of your upkeep, look at the top card of your library. You may reveal it if it's a land card. Create a 1/1 blue Fish creature token if you revealed it this way. Then draw a card.");
        assert!(!talent.contains("made2"), "{talent}");
        assert!(
            talent
                .contains("ThisWay(Reveals { who: You, what: Objects { quant: Bound(0) /* made */"),
            "{talent}"
        );
    }

    #[test]
    fn what_is_said_of_the_card_a_branch_returns_is_the_branchs() {
        // [branch-owns-new-object]: the returned card is a new object, there
        // only if you paid.
        let phoenix = read_bound("Creature — Phoenix", "Whenever an instant or sorcery spell you control deals damage to an opponent or battle, you may pay {R}. If you do, return this card from your graveyard to the battlefield. It gains haste until end of turn.");
        assert!(
            phoenix.contains("order: None }, Modify { what: Objects { quant: SelfRef"),
            "{phoenix}"
        );
        assert!(
            phoenix.ends_with("dur: UntilEndOfTurn }])], limits: [] }"),
            "{phoenix}"
        );
        // Near miss: a branch that does not move the card leaves the
        // sentence after it outside.
        let other = read_bound("Creature — Phoenix", "Whenever you cast a spell, you may pay {R}. If you do, draw a card. This creature gains haste until end of turn.");
        assert!(other.contains("}]), Modify {"), "{other}");
    }

    #[test]
    fn repeat_until_no_one_puts_a_card_onto_the_battlefield() {
        // [until-no-one]: Hypergenesis goes again after any pass that put
        // a card onto the battlefield.
        let hyper = read_bound("Sorcery", "Starting with you, each player may put an artifact, creature, enchantment, or land card from their hand onto the battlefield. Repeat this process until no one puts a card onto the battlefield.");
        assert!(
            hyper.contains("If { order: Leading, cond: DoneThisWay { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Card), posts: [], or: None } }, how: PutOntoBattlefield }, then: [RepeatProcess] }"),
            "{hyper}"
        );
        // Near miss: another zone is no put onto the battlefield.
        let grave = read_bound("Sorcery", "Starting with you, each player may put a card from their hand onto the battlefield. Repeat this process until no one puts a card into their graveyard.");
        assert!(grave.contains("BROKE"), "{grave}");
    }

    #[test]
    fn you_may_repeat_this_process_any_number_of_times() {
        // [may-repeat]: Ad Nauseam's choice after each pass.
        let ad = read_bound("Instant", "Reveal the top card of your library and put that card into your hand. You lose life equal to its mana value. You may repeat this process any number of times.");
        assert!(ad.starts_with("Spell([Process(["), "{ad}");
        assert!(
            ad.contains("May { who: You, then: [RepeatProcess] }"),
            "{ad}"
        );
        // Near miss: only you choose so; another player is no row of it.
        let other = read_bound("Sorcery", "Target opponent draws two cards. Target opponent may repeat this process any number of times.");
        assert!(other.contains("BROKE"), "{other}");
    }

    #[test]
    fn that_player_is_the_one_whose_turn_the_spell_is_cast_in() {
        // [whose-turn-player]: Delirium.
        let delirium = read_bound("Instant", "Cast this spell only during an opponent's turn.\nTap target creature that player controls. That creature deals damage equal to its power to the player.");
        assert!(
            delirium.contains("posts: [Controller(Active)]"),
            "{delirium}"
        );
        assert!(delirium.contains("to: [Player(Active)]"), "{delirium}");
        // Near miss: another window names no player.
        let combat = read_bound(
            "Instant",
            "Cast this spell only during combat.\nTap target creature that player controls.",
        );
        assert!(combat.contains("posts: [Controller(That)]"), "{combat}");
    }

    #[test]
    fn a_damage_is_never_dealt_to_its_own_source() {
        // [recipient-not-source]: "it" after "to" is the target, not ~.
        let bring_low = read_bound("Instant", "Some Card deals 3 damage to target creature. If that creature has a +1/+1 counter on it, Some Card deals 5 damage to it instead.");
        assert!(
            bring_low.contains("n: N(5), to: [Objects(Objects { quant: Bound(0) /* target */"),
            "{bring_low}"
        );
        // Near misses: an object said inside the recipient may be the
        // source, "the player or planeswalker it's attacking" (Myr
        // Battlesphere) and "its controller" (Ana Battlemage).
        let sphere = read_bound("Artifact Creature — Myr Construct", "Whenever this creature attacks, you may tap X untapped Myr you control. If you do, this creature gets +X/+0 until end of turn and deals X damage to the player or planeswalker it's attacking.");
        assert!(
            sphere.contains("to: [AttackedBy(Objects { quant: SelfRef"),
            "{sphere}"
        );
        let ana = read_bound("Creature — Human Wizard", "When this creature enters, if it was kicked with its {1}{B} kicker, tap target untapped creature and that creature deals damage equal to its power to its controller.");
        assert!(
            ana.contains("to: [Player(ControllerOf(Objects { quant: Bound(0) /* target */"),
            "{ana}"
        );
    }

    #[test]
    fn cast_this_spell_only_during_a_window() {
        let fog = read_bound("Instant", "Cast this spell only during the declare attackers step and only if you've been attacked this step.");
        assert!(
            fog.contains("CastOnly([OnlyIf(InStep(DeclareAttackers(The))), OnlyIf(YouWereAttackedThisStep)])"),
            "{fog}"
        );
        let both = read_bound(
            "Instant",
            "Cast this spell only during combat on your turn before blockers are declared.",
        );
        assert!(
            both.contains(
                "OnlyIf(And([DuringCombat, ItsYourTurn, BeforeThisCombat(BlockersDeclared)]))"
            ),
            "{both}"
        );
        // Beside "during combat", the point is that combat's (Winter's
        // Chill); alone, the turn's first combat's (Rapid Fire).
        let chill = read_bound(
            "Instant",
            "Cast this spell only during combat before blockers are declared.",
        );
        assert!(
            chill.contains("OnlyIf(And([DuringCombat, BeforeThisCombat(BlockersDeclared)]))"),
            "{chill}"
        );
        let rapid = read_bound(
            "Instant",
            "Cast this spell only before blockers are declared.",
        );
        assert!(
            rapid.contains("OnlyIf(Before(BlockersDeclared))"),
            "{rapid}"
        );
        let frenzy = read_bound(
            "Instant",
            "Cast this spell only before combat or during combat before blockers are declared.",
        );
        assert!(
            frenzy.contains(
                "Or([Before(Combat), And([DuringCombat, BeforeThisCombat(BlockersDeclared)])])"
            ),
            "{frenzy}"
        );
        // [cast-only]: a limit only an activation has is no spell's.
        let sorcery = read_bound("Instant", "Cast this spell only as a sorcery.");
        assert!(sorcery.starts_with("BROKE"), "{sorcery}");
        // Only the steps a window names: "during your draw step" is none.
        let draw = read_bound(
            "Artifact",
            "{T}: Draw a card. Activate only during your draw step.",
        );
        assert!(draw.starts_with("BROKE"), "{draw}");
        let act = read_bound(
            "Artifact",
            "{T}: Draw a card. Activate only during your turn, before attackers are declared.",
        );
        assert!(
            act.contains("limits: [OnlyIf(And([ItsYourTurn, Before(AttackersDeclared)]))]"),
            "{act}"
        );
    }

    #[test]
    fn target_opponent_chooses_one_of_the_revealed_cards() {
        let intuition = read_bound("Sorcery", "Search your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.");
        assert!(
            intuition.contains("posts: [FromAmong(Objects { quant: Bound(0) /* found */"),
            "{intuition}"
        );
        // [one-of-them]: only a choice's bare number ends its sentence.
        let sac = read_bound(
            "Sorcery",
            "Search your library for three cards and reveal them. Target opponent sacrifices one.",
        );
        assert!(!sac.contains("FromAmong"), "{sac}");
    }
}

#[cfg(test)]
mod round_b61 {
    use super::*;
    use ast::*;

    fn lines(type_line: &str, text: &str) -> Vec<Line> {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face_unresolved(&face, "Some Card")
    }

    fn read(type_line: &str, text: &str) -> Vec<Ability> {
        lines(type_line, text)
            .into_iter()
            .map(|l| match l.parsed {
                Ok(a) => a,
                Err(b) => panic!("{}: broke at {:?} after {:?}", l.text, b.at, b.read),
            })
            .collect()
    }

    #[test]
    fn an_untap_limit_is_the_players_own_untap_step() {
        let moon = read(
            "Artifact",
            "Players can't untap more than one nonbasic land during their untap steps.",
        );
        assert!(matches!(&moon[0], Ability::Static(s) if matches!(&s[..],
            [Static::PlayerRestrict { who: Player::Each, rules }]
                if matches!(&rules[..], [PlayerRule::CantUntapMoreThan { n: 1, .. }]))));
        let wurm = read(
            "Creature — Wurm",
            "You can't untap more than one land during your untap step.",
        );
        assert!(matches!(&wurm[0], Ability::Static(s) if matches!(&s[..],
            [Static::PlayerRestrict { who: Player::You, rules }]
                if matches!(&rules[..], [PlayerRule::CantUntapMoreThan { n: 1, .. }]))));
        // Near miss: the limit is the untap step's alone, so another step
        // is refused rather than read as the untap step.
        let upkeep = lines(
            "Artifact",
            "Players can't untap more than one land during their upkeeps.",
        );
        assert!(upkeep[0].parsed.is_err());
    }

    #[test]
    fn descended_is_a_permanent_card_put_into_the_graveyard_this_turn() {
        let bat = read(
            "Creature — Bat",
            "At the beginning of your end step, if you descended this turn, scry 1.",
        );
        let s = format!("{:?}", bat[0]);
        assert!(
            s.contains("InterveningIf(At(EndStep(Yours)), DidThisTurn(PutInto { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(PermanentCard), posts: [], or: None } }, to: Graveyard(You), from: Anywhere }))"),
            "{s}"
        );
        // Near miss: CR 700.11 says "this turn" alone, so another span is
        // refused rather than read as this turn.
        let last = lines(
            "Creature — Bat",
            "At the beginning of your end step, if you descended last turn, scry 1.",
        );
        assert!(last[0].parsed.is_err());
    }

    #[test]
    fn cards_put_into_a_graveyard_this_turn_are_counted_by_the_moves() {
        let sanity = read(
            "Enchantment — Aura Curse",
            "At the beginning of each end step, enchanted player mills X cards, where X is the number of cards put into their graveyard from anywhere this turn.",
        );
        let s = format!("{:?}", sanity[0]);
        assert!(s.contains("Mill { who: Enchanted, n: X }"), "{s}");
        assert!(
            s.contains("x: MovedThisTurn(PutInto { what: Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Card), posts: [], or: None } }, to: Graveyard(That), from: Anywhere })"),
            "{s}"
        );
        // Near miss: the count is of this turn's moves alone, so one with
        // no span is refused rather than read as this turn.
        let ever = lines(
            "Enchantment — Aura Curse",
            "At the beginning of each end step, target player mills X cards, where X is the number of cards put into their graveyard from anywhere.",
        );
        assert!(ever[0].parsed.is_err());
    }

    #[test]
    fn enchanted_player_is_a_subject() {
        let wound = read(
            "Enchantment — Aura Curse",
            "Enchanted player can't gain life.",
        );
        assert!(format!("{:?}", wound[0])
            .contains("PlayerRestrict { who: Enchanted, rules: [CantGainLife] }"));
        // Near miss: "enchanted opponent" is said only as a possessive of a
        // step (Tenuous Truce), never as a subject.
        let opponent = lines(
            "Enchantment — Aura Curse",
            "Enchanted opponent can't gain life.",
        );
        assert!(opponent[0].parsed.is_err());
    }

    #[test]
    fn any_players_own_turn_is_the_activators() {
        let well = read(
            "Artifact",
            "{2}: Draw a card. Any player may activate this ability but only during their draw step.",
        );
        assert!(format!("{:?}", well[0])
            .contains("limits: [AnyPlayerMayActivate, OnlyIf(InStep(DrawStep(Yours)))]"));
        let dungeon = read(
            "Enchantment",
            "Pay 5 life: Destroy this enchantment. Any player may activate this ability but only during their turn.",
        );
        assert!(format!("{:?}", dungeon[0])
            .contains("limits: [AnyPlayerMayActivate, OnlyDuringYourTurn]"));
        // Near miss: only the turn, the upkeep and the draw step are read
        // as the activator's.
        let end = lines(
            "Artifact",
            "{2}: Draw a card. Any player may activate this ability but only during their end step.",
        );
        assert!(end[0].parsed.is_err());
    }

    #[test]
    fn tap_and_goad_taps_the_goaded() {
        let face = Face {
            name: "Some Card",
            type_line: "Sorcery",
            text:
                "Each opponent chooses a creature they control. Tap and goad the chosen creatures.",
        };
        let shriek: Vec<Ability> = read_face(&face, "Some Card")
            .into_iter()
            .filter_map(|l| l.parsed.ok())
            .collect();
        let s = format!("{:?}", shriek[0]);
        assert!(s.contains("Tap(Objects { quant: Bound(0)"), "{s}");
        assert!(
            s.contains("ActionOn { who: You, name: \"goad\", what: Objects { quant: Bound(0)"),
            "{s}"
        );
        assert!(!s.contains("name: \"tap\""), "{s}");
        // Near miss: "exile" has a rule of its own, so the pair is not a
        // keyword action's, and a bare "Tap" taps nothing.
        let exile = lines("Sorcery", "Tap and exile target creature.");
        assert!(exile[0].parsed.is_err());
    }

    fn bound(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face(&face, "Some Card")
            .into_iter()
            .filter_map(|l| l.parsed.ok())
            .map(|a| format!("{a:?}"))
            .collect()
    }

    #[test]
    fn the_player_who_may_search_puts_the_card() {
        let giant = bound(
            "Creature — Giant",
            "When this creature enters, each other player may search their library for a land card and put that card onto the battlefield.",
        );
        assert!(
            giant.contains("Performed { by: EachOtherPlayer, effect: Move"),
            "{giant}"
        );
        // Near miss: your own may leaves the move bare, yours.
        let yours = bound(
            "Sorcery",
            "You may search your library for a land card and put that card onto the battlefield.",
        );
        assert!(yours.contains("Move {"), "{yours}");
        assert!(!yours.contains("Performed"), "{yours}");
    }

    #[test]
    fn each_creature_has_its_own_counter() {
        let promise = bound(
            "Sorcery",
            "Each player puts a vow counter on a creature they control and sacrifices the rest. Each of those creatures can't attack you or planeswalkers you control for as long as it has a vow counter on it.",
        );
        assert!(
            promise.contains("ForAsLongAs(HasCounter { what: Objects { quant: Itself"),
            "{promise}"
        );
        // Near miss: one target's counter is that target's, no set's.
        let morgul = bound(
            "Land",
            "{3}{B}, {T}: Put a shadow counter on target creature. For as long as that creature has a shadow counter on it, it's a Wraith in addition to its other types.",
        );
        assert!(
            morgul.contains("ForAsLongAs(HasCounter { what: Objects { quant: Bound(0)"),
            "{morgul}"
        );
    }
}

#[cfg(test)]
mod round_b66 {
    use super::*;

    fn bound(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face(&face, "Some Card")
            .into_iter()
            .filter_map(|l| l.parsed.ok())
            .map(|a| format!("{a:?}"))
            .collect()
    }

    #[test]
    fn a_repeated_controller_leaves_it_the_searched_card() {
        let field = bound(
            "Land",
            "{2}, {T}, Sacrifice this land: Destroy target nonbasic land an opponent controls. That land's controller may search their library for a basic land card, put it onto the battlefield, then shuffle.",
        );
        assert!(
            field.contains("then: [With { bind: [Objects { quant: One"),
            "{field}"
        );
        assert!(
            field.contains("Performed { by: ControllerOf(Objects { quant: Bound(1)"),
            "{field}"
        );
        assert!(
            field.contains("effect: Move { what: Objects { quant: Bound(0)"),
            "{field}"
        );
        // Near miss: a controller said in the text names its object again,
        // so "it" is the spell, not the creature exchanged with it.
        let swap = bound(
            "Instant",
            "Exchange control of target noncreature spell and target creature. Then the spell's controller may choose new targets for it.",
        );
        assert!(
            swap.contains("May { who: ControllerOf(Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Spell)"),
            "{swap}"
        );
        assert!(
            swap.contains("then: [ChooseNewTargets(Objects { quant: Bound(0)"),
            "{swap}"
        );
    }

    #[test]
    fn a_lead_duration_reaches_through_a_lone_may_or_where() {
        let fly = bound(
            "Artifact Creature — Insect",
            "{4}: Roll a d6. Until end of turn, you may have this artifact become an X/X Insect artifact creature with flying, where X is the result.",
        );
        assert!(!fly.contains("During"), "{fly}");
        assert!(
            fly.contains("dur: UntilEndOfTurn }], x: DieResult"),
            "{fly}"
        );
        // Near miss: two effects inside the "where" share the duration, so
        // the `During` stays.
        let two = bound(
            "Creature — Construct",
            "When this creature enters, until end of turn, target creature you control gets +X/+0 and target creature an opponent controls gets -0/-X, where X is the number of artifacts you control.",
        );
        assert!(
            two.contains("During { dur: UntilEndOfTurn, then: [Where"),
            "{two}"
        );
    }
    #[test]
    fn you_and_a_list_of_permanents_have_the_keywords() {
        let shalai = bound(
            "Legendary Creature — Angel",
            "You, planeswalkers you control, and other creatures you control have hexproof.",
        );
        assert_eq!(
            shalai.matches("has: [Keyword { name: \"hexproof\"").count(),
            2,
            "{shalai}"
        );
        assert!(shalai.starts_with("Static([YouHave("), "{shalai}");
        // Near miss: an "or" list is one of them, which no static says.
        let or = bound(
            "Legendary Creature — Angel",
            "You, planeswalkers you control, or other creatures you control have hexproof.",
        );
        assert!(!or.contains("YouHave"), "{or}");
    }

    #[test]
    fn cards_put_into_exile_from_either_zone() {
        let laelia = bound(
            "Legendary Creature — Human Warrior",
            "Whenever one or more cards are put into exile from your library and/or your graveyard, put a +1/+1 counter on this creature.",
        );
        assert!(
            laelia.contains("from: AnyOf([Library(You), Graveyard(You)])"),
            "{laelia}"
        );
        // Near miss: one zone stays that zone.
        let vizier = bound(
            "Creature — Cat Demon",
            "Whenever one or more cards are put into exile from your graveyard, put that many +1/+1 counters on this creature.",
        );
        assert!(vizier.contains("from: Graveyard(You) })"), "{vizier}");
    }
}

#[cfg(test)]
mod round_b67 {
    use super::*;

    fn bound(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face(&face, "Some Card")
            .into_iter()
            .filter_map(|l| l.parsed.ok())
            .map(|a| format!("{a:?}"))
            .collect()
    }

    #[test]
    fn a_binder_nothing_points_back_at_goes() {
        // CR 611.2c: the restriction covers planeswalkers you control
        // later, so no `With` fixes them as the spell resolves.
        let promise = bound(
            "Sorcery",
            "Each player puts a vow counter on a creature they control and sacrifices the rest. Each of those creatures can't attack you or planeswalkers you control for as long as it has a vow counter on it.",
        );
        assert!(!promise.contains("Type(\"planeswalker\")], kind: None, posts: [Controller(You)], or: None } }], then"), "{promise}");
        assert!(
            promise.contains("Objects(Objects { quant: Plural, filter: Filter { alts: [[Type(\"planeswalker\")]]"),
            "{promise}"
        );
        let vaults = bound(
            "Sorcery",
            "Return all artifact and enchantment cards from all graveyards to the battlefield under their owners' control.",
        );
        assert!(
            vaults.starts_with("Spell([Move { what: Objects { quant: All"),
            "{vaults}"
        );
        // Near miss: "They gain haste" points back at the returned cards,
        // so their binder stays.
        let wake = bound(
            "Sorcery",
            "Return all artifact cards from your graveyard to the battlefield. They gain haste until end of turn.",
        );
        assert!(
            wake.starts_with("Spell([With { bind: [Objects { quant: All"),
            "{wake}"
        );
    }

    #[test]
    fn kotose_plays_any_one_of_every_card_it_exiled() {
        let kotose = bound(
            "Legendary Creature — Human Ninja",
            "When Some Card enters, exile target card other than a basic land card from an opponent's graveyard. Search that player's graveyard, hand, and library for any number of cards with the same name as that card and exile them. Then that player shuffles. For as long as you control Some Card, you may play one of the exiled cards, and you may spend mana as though it were mana of any color to cast it.",
        );
        // The pool is the target and the found cards ([marked-pool]).
        assert!(
            kotose.contains("FromAmong(Objects { quant: Bounds([Bound(1), Bound(0)])"),
            "{kotose}"
        );
        // The one card is picked as it is played ([spend-on-one-of]).
        assert!(
            kotose.contains("Cast { verb: Play, what: Objects { quant: N(N(1))"),
            "{kotose}"
        );
        assert!(
            kotose.contains("uses: [Cast(Objects { quant: Itself"),
            "{kotose}"
        );
        // Near miss: one exile, so "the exiled cards" is that one binder.
        let doom = bound(
            "Enchantment",
            "When the fifth plan counter is put on this enchantment, sacrifice it. When you do, target opponent exiles the top five cards of their library. You may cast up to two spells from among the exiled cards without paying their mana costs.",
        );
        assert!(doom.contains("FromAmong(Objects { quant: Bound("), "{doom}");
        // Near miss: a card chosen as the ability resolves is that card.
        let prisoners = bound(
            "Sorcery",
            "Exile the top three cards of target opponent's library. Choose one of them. Until the end of your next turn, you may play that card, and you may spend mana as though it were mana of any color to cast it.",
        );
        assert!(
            prisoners.contains("uses: [Cast(Objects { quant: Bound("),
            "{prisoners}"
        );
    }

    #[test]
    fn a_player_who_untaps_performs_it() {
        let hokori = bound(
            "Legendary Creature — Spirit",
            "At the beginning of each player's upkeep, that player untaps a land they control.",
        );
        assert!(
            hokori.contains("Performed { by: That, effect: Untap(Objects { quant: One"),
            "{hokori}"
        );
        let wire = bound(
            "Artifact",
            "At the beginning of each player's upkeep, that player taps an untapped artifact, creature, or land they control for each fade counter on this artifact.",
        );
        assert!(
            wire.contains("Performed { by: That, effect: Tap("),
            "{wire}"
        );
        // Near miss: "untap" as the rule a static changes, no player doing it.
        let waters = bound(
            "Enchantment",
            "Lands don't untap during their controllers' untap steps.",
        );
        assert!(!waters.contains("Performed"), "{waters}");
    }

    #[test]
    fn spells_they_cast_this_turn_are_that_players() {
        let loremaster = bound(
            "Creature — Human Wizard",
            "At the beginning of each player's draw step, that player may draw an additional card. If they do, spells they cast this turn cost {2} more to cast.",
        );
        assert!(
            loremaster.contains("posts: [WillCastThisTurn(That)]"),
            "{loremaster}"
        );
        // Near miss: spells they've already cast this turn are the past
        // tense's post.
        let past = bound(
            "Sorcery",
            "Target player loses 1 life for each spell they've cast this turn.",
        );
        assert!(!past.contains("WillCastThisTurn"), "{past}");
    }
}

#[cfg(test)]
mod round_b76 {
    use super::*;

    fn bound(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        read_face(&face, "Some Card")
            .into_iter()
            .filter_map(|l| l.parsed.ok())
            .map(|a| format!("{a:?}"))
            .collect()
    }

    #[test]
    fn a_search_names_its_zones_and_whether_each_must_be_searched() {
        let arcavios = bound(
            "Enchantment — Siege",
            "When this Siege enters, search your library, graveyard, and/or outside the game for an instant or sorcery card you own, reveal it, and put it into your hand. If you search your library this way, shuffle.",
        );
        assert!(
            arcavios
                .contains("zones: [Library(You), Graveyard(You), OutsideTheGame], either: true"),
            "{arcavios}"
        );
        let both = bound(
            "Sorcery",
            "Search your library and graveyard for a basic land card, reveal it, put it into your hand, then shuffle.",
        );
        assert!(
            both.contains("zones: [Library(You), Graveyard(You)], either: false"),
            "{both}"
        );
        // Near miss: a list of three without its serial comma would render
        // with one, so it is not read.
        let glass = bound(
            "Creature — Human",
            "When this creature enters, you may search your graveyard, hand and/or library for an Aura card and put it onto the battlefield.",
        );
        assert!(!glass.contains("Search {"), "{glass}");
    }

    #[test]
    fn the_chosen_cards_after_a_search_are_the_cards_found() {
        let doomsday = bound(
            "Sorcery",
            "Search your library and graveyard for five cards and exile the rest. Put the chosen cards on top of your library in any order. You lose half your life, rounded up.",
        );
        assert!(doomsday.contains("Spell("), "{doomsday}");
        assert!(!doomsday.contains("Unresolved"), "{doomsday}");
        // Near miss: cards a draw moved were never chosen.
        let drawn = bound(
            "Sorcery",
            "Draw two cards. Put the chosen cards on top of your library in any order.",
        );
        assert!(drawn.contains("Spell("), "{drawn}");
        assert!(drawn.contains("Unresolved"), "{drawn}");
    }

    const BALANCE: &str = "Each player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest.";

    #[test]
    fn balance_keeps_as_many_as_the_player_with_the_fewest() {
        let restore = bound(
            "Sorcery",
            &format!("{BALANCE} Players sacrifice creatures and discard cards the same way."),
        );
        assert!(restore.contains("Spell("), "{restore}");
        assert_eq!(
            restore.matches("NFromEach(FewestOfAnyPlayer(").count(),
            3,
            "{restore}"
        );
        assert_eq!(
            restore.matches("Sacrifice { who: Each").count(),
            2,
            "{restore}"
        );
        assert_eq!(
            restore.matches("Discard { who: Each").count(),
            1,
            "{restore}"
        );
        assert!(restore.contains(r#"posts: [In(Hand(That))]"#), "{restore}");
        // Near miss: the player with the most is not this amount.
        let most = bound("Sorcery", &BALANCE.replace("fewest", "most"));
        assert!(!most.contains("FewestOfAnyPlayer"), "{most}");
    }

    #[test]
    fn the_same_way_is_only_a_kind_its_verb_can_take() {
        // Near miss: creatures are sacrificed, never discarded.
        let wrong = bound(
            "Sorcery",
            &format!("{BALANCE} Players discard creatures the same way."),
        );
        assert!(!wrong.contains("Spell("), "{wrong}");
    }

    #[test]
    fn what_is_in_a_pile_keeps_its_own_noun() {
        let liliana = bound(
            "Sorcery",
            "Separate all permanents target player controls into two piles. That player sacrifices all permanents in the pile of their choice.",
        );
        assert!(
            liliana.contains("posts: [InPile(Objects { quant: Bound(0)"),
            "{liliana}"
        );
        // Near miss: "in" before what is no pile is not this post.
        let near = bound(
            "Sorcery",
            "Separate all permanents target player controls into two piles. That player sacrifices all permanents in the graveyard of their choice.",
        );
        assert!(!near.contains("InPile"), "{near}");
    }

    #[test]
    fn a_cost_paid_any_number_of_times_is_one_payment_and_its_reflexive_trigger() {
        let intrepid = bound(
            "Creature — Human Warrior",
            "When this creature enters, you may pay {1}{W} any number of times. When you pay this cost one or more times, put that many valor counters on this creature.",
        );
        assert!(
            intrepid.contains("Repeatedly { cost: [Mana(Mana([\"1\", \"W\"]))], max: None }"),
            "{intrepid}"
        );
        assert!(
            intrepid.contains("WhenYouDo([PutCounters { n: ThatMany"),
            "{intrepid}"
        );
        let frillback = bound(
            "Creature — Dinosaur",
            "When this creature enters, you may pay {G} up to three times. When you pay this cost one or more times, choose up to that many —\n• Destroy target artifact or enchantment.\n• You gain 4 life.",
        );
        assert!(frillback.contains("max: Some(3)"), "{frillback}");
        assert!(
            frillback.contains("WhenYouDo([Modal { choose: UpToAmount(ThatMany)"),
            "{frillback}"
        );
        // Near miss: the phrase after a payment made once is not read as
        // "when you do": only a repeated payment is paid "one or more times".
        let once = bound(
            "Creature — Human Warrior",
            "When this creature enters, you may pay {1}{W}. When you pay this cost one or more times, put that many valor counters on this creature.",
        );
        assert!(!once.contains("Triggered"), "{once}");
    }

    #[test]
    fn a_reflexive_trigger_can_be_modal() {
        let gorbag = bound(
            "Legendary Creature — Orc Soldier",
            "Whenever a Goblin or Orc you control deals combat damage to a player, you may sacrifice it. When you do, choose one —\n• Draw a card.\n• Create a Treasure token.",
        );
        assert!(
            gorbag.contains("WhenYouDo([Modal { choose: One"),
            "{gorbag}"
        );
        // Near miss: a "when you do" with no modes after its "choose" is
        // still read as clauses, never as a modal with none.
        let near = bound(
            "Legendary Creature — Orc Soldier",
            "Whenever a Goblin or Orc you control deals combat damage to a player, you may sacrifice it. When you do, choose target creature. It gets +1/+1 until end of turn.",
        );
        assert!(
            near.contains("Triggered") && !near.contains("Modal"),
            "{near}"
        );
    }

    #[test]
    fn a_player_tapping_a_creature_is_its_own_event() {
        let hylda = bound(
            "Legendary Creature — Giant Wizard",
            "Whenever you tap an untapped creature an opponent controls, this creature gets +2/+1 until end of turn.",
        );
        assert!(hylda.contains("When(Taps { who: You"), "{hylda}");
        // Near miss: tapping for mana stays its own event.
        let mana = bound(
            "Creature — Elf",
            "Whenever you tap a Forest for mana, this creature gets +2/+1 until end of turn.",
        );
        assert!(
            mana.contains("TapsForMana") && !mana.contains("Taps {"),
            "{mana}"
        );
    }

    #[test]
    fn as_you_untap_is_done_in_the_untap_step_with_no_trigger() {
        let paradise = bound(
            "Land",
            "{T}: Add one mana of any color. During your next untap step, as you untap your permanents, return this land to its owner's hand.",
        );
        assert!(
            paradise.contains("AsYouUntap { whose: YourNext"),
            "{paradise}"
        );
        // Near miss: no other step is one you untap your permanents in.
        let upkeep = bound(
            "Land",
            "{T}: Add one mana of any color. During your next upkeep, as you untap your permanents, return this land to its owner's hand.",
        );
        assert!(!upkeep.contains("AsYouUntap"), "{upkeep}");
    }

    #[test]
    fn a_creature_type_chosen_as_a_cost_is_the_chosen_type_later() {
        let reunion = bound(
            "Sorcery",
            "As an additional cost to cast this spell, you may choose a creature type and behold two creatures of that type.\nSearch your library for a creature card with mana value X or less, reveal it, put it into your hand, then shuffle. If this spell's additional cost was paid and the revealed card is the chosen type, put that card onto the battlefield instead of putting it into your hand.",
        );
        assert!(
            reunion.contains("OptionalAdditionalCost([Choose(CreatureType), ActionOn"),
            "{reunion}"
        );
        assert!(reunion.contains("posts: [OfChosenType]"), "{reunion}");
        // Near misses: no other choice is read as a cost, and no other
        // chosen quality as the chosen type.
        let color = bound(
            "Sorcery",
            "As an additional cost to cast this spell, choose a color.",
        );
        assert!(!color.contains("Choose(Color)"), "{color}");
        let chosen_color = bound(
            "Sorcery",
            "Search your library for a creature card, reveal it, put it into your hand, then shuffle. If the revealed card is the chosen color, you gain 3 life.",
        );
        assert!(!chosen_color.contains("OfChosenType"), "{chosen_color}");
    }

    #[test]
    fn domain_does_the_clause_once_per_basic_land_type_counted() {
        let might = bound(
            "Instant",
            "Domain — Target creature gets +1/+1 until end of turn for each basic land type among lands you control.",
        );
        assert!(
            might.contains("Repeat { times: NumberOfBasicLandTypes("),
            "{might}"
        );
        // A keyword granted beside the pump is granted even with no type
        // counted, so it stands before the loop ([grant-outside-loop]).
        let tromp = bound(
            "Sorcery",
            "Domain — Until end of turn, creatures you control gain trample and get +1/+1 for each basic land type among lands you control.",
        );
        assert!(
            tromp.contains("pt: None, gains: [Keyword { name: \"trample\", param: None }]")
                && tromp.contains("then: [Modify { what: Objects { quant: Plural, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(You)], or: None } }, pt: Some(Pt { power: N(1), toughness: N(1), signed: true }), gains: []"),
            "{tromp}"
        );
    }

    #[test]
    fn domain_life_tokens_and_discards_are_one_event_of_that_many() {
        let stream = bound(
            "Sorcery",
            "Domain — You gain 2 life for each basic land type among lands you control.",
        );
        assert!(
            stream.contains("GainLife { who: You, n: Twice(NumberOfBasicLandTypes("),
            "{stream}"
        );
        assert!(!stream.contains("Repeat"), "{stream}");
        let spores = bound(
            "Sorcery",
            "Domain — Create a 1/1 green Saproling creature token for each basic land type among lands you control.",
        );
        assert!(spores.contains("n: NumberOfBasicLandTypes("), "{spores}");
        let voices = bound(
            "Sorcery",
            "Domain — Target player discards a card for each basic land type among lands you control.",
        );
        assert!(
            voices.contains("quant: N(NumberOfBasicLandTypes("),
            "{voices}"
        );
        // Near misses: an amount the tree has no product for, and a discard
        // of a described card, keep the loop rather than guess.
        let five = bound(
            "Sorcery",
            "Domain — You gain 5 life for each basic land type among lands you control.",
        );
        assert!(!five.contains("GainLife { who: You, n: NumberOf"), "{five}");
        let described = bound(
            "Sorcery",
            "Domain — Target player discards a creature card for each basic land type among lands you control.",
        );
        assert!(!described.contains("quant: N(NumberOf"), "{described}");
    }

    #[test]
    fn a_keyword_granted_beside_a_counted_pump_is_granted_outside_the_loop() {
        let haldir = bound(
            "Creature",
            "{5}{G}: Until end of turn, other Elves you control gain vigilance and get +1/+1 for each +1/+1 counter on Some Card.",
        );
        assert!(
            haldir.contains("During { dur: UntilEndOfTurn, then: [Modify {")
                && haldir
                    .contains("pt: None, gains: [Keyword { name: \"vigilance\", param: None }]")
                && haldir.contains("ForEach { order: Trailing"),
            "{haldir}"
        );
        // Near miss: a pump with no keyword beside it stays the loop's
        // one clause.
        let might = bound(
            "Instant",
            "Until end of turn, target creature gets +1/+1 for each Forest you control.",
        );
        assert!(
            !might.contains("pt: None") && might.contains("ForEach { order: Trailing"),
            "{might}"
        );
    }

    #[test]
    fn a_trailing_for_each_on_one_event_verb_is_its_amount() {
        let post = bound(
            "Land",
            "When Some Card enters, you gain 1 life for each Locus on the battlefield.",
        );
        assert!(post.contains("GainLife { who: You, n: CountOf("), "{post}");
        assert!(!post.contains("ForEach"), "{post}");
        let troops = bound(
            "Sorcery",
            "Tap any number of untapped creatures you control. You gain 4 life for each creature tapped this way.",
        );
        assert!(troops.contains("n: Twice(Twice(CountOf("), "{troops}");
        let match_odds = bound(
            "Instant",
            "Create a 1/1 white Ally creature token. Put a +1/+1 counter on it for each creature your opponents control.",
        );
        assert!(
            match_odds.contains("PutCounters { n: CountOf("),
            "{match_odds}"
        );
        let sludge = bound(
            "Sorcery",
            "Target player discards a card for each Swamp you control.",
        );
        assert!(sludge.contains("quant: N(CountOf("), "{sludge}");
        // Near misses: a draw is a card at a time (CR 121.2), and a
        // sacrifice is no amount the verb holds, so both keep the loop.
        let draw = bound("Sorcery", "Draw a card for each creature you control.");
        assert!(draw.contains("ForEach { order: Trailing"), "{draw}");
        let malfegor = bound(
            "Sorcery",
            "Each opponent sacrifices a creature of their choice for each card in your hand.",
        );
        assert!(malfegor.contains("ForEach { order: Trailing"), "{malfegor}");
        // A life gain of five has no product in the tree: it loops, and
        // the per-pass-event lint counts it.
        let five = bound("Sorcery", "You gain 5 life for each creature you control.");
        assert!(five.contains("ForEach { order: Trailing"), "{five}");
    }

    #[test]
    fn a_lone_clause_counted_per_kick_point_result_or_vote_is_its_amount() {
        let wolfbriar = bound(
            "Creature",
            "When Some Card enters, create a 2/2 green Wolf creature token for each time it was kicked.",
        );
        assert!(
            wolfbriar.contains("Create { who: You, n: TimesKicked")
                && !wolfbriar.contains("Repeat"),
            "{wolfbriar}"
        );
        let hydra = bound(
            "Creature",
            "If damage would be dealt to Some Card, prevent that damage. Put a -1/-1 counter on Some Card for each 1 damage prevented this way.",
        );
        assert!(
            hydra.contains("PutCounters { n: DamagePrevented") && !hydra.contains("Repeat"),
            "{hydra}"
        );
        let clown = bound(
            "Artifact",
            "When Some Card enters, roll X six-sided dice. For each odd result, create a 1/1 white Clown Robot artifact creature token. For each even result, put a +1/+1 counter on Some Card.",
        );
        assert!(
            clown.contains("n: RolledResults(Odd)") && !clown.contains("Repeat"),
            "{clown}"
        );
        // Near misses: a draw per kick is a card at a time (CR 121.2), and
        // five tokens per result have no product in the tree, so both keep
        // the loop.
        let draw = bound(
            "Creature",
            "When Some Card enters, draw a card for each time it was kicked.",
        );
        assert!(draw.contains("Repeat { times: TimesKicked"), "{draw}");
        let five = bound(
            "Artifact",
            "When Some Card enters, roll X six-sided dice. For each odd result, create five 1/1 white Clown Robot artifact creature tokens.",
        );
        assert!(
            five.contains("Repeat { times: RolledResults(Odd)"),
            "{five}"
        );
    }

    #[test]
    fn each_other_creature_that_becomes_a_copy_is_other_than_the_copied_one() {
        let naga = bound(
            "Creature",
            "{2}{U}: Put a +1/+1 counter on target nonlegendary creature you control. Each other creature you control becomes a copy of that creature until end of turn.",
        );
        assert!(
            naga.contains("alts: [[OtherThan(Objects { quant: Bound(0)"),
            "{naga}"
        );
        // Mirrorweave's target, said after "other", is chosen first and
        // named back ([target-before-copy]).
        let weave = bound(
            "Instant",
            "Each other creature becomes a copy of target nonlegendary creature until end of turn.",
        );
        assert!(
            weave.contains("alts: [[OtherThan(Objects { quant: Bound(0)")
                && !weave.contains("State(Other)"),
            "{weave}"
        );
    }

    #[test]
    fn a_leading_for_each_on_one_event_verb_is_its_amount() {
        let bounty = bound(
            "Sorcery",
            "For each land you control, create a Treasure token.",
        );
        assert!(
            bounty.contains("Create { who: You, n: CountOf(") && !bounty.contains("ForEach"),
            "{bounty}"
        );
        let maggots = bound(
            "Creature",
            "When Some Card enters, discard any number of creature cards. For each card discarded this way, put two +1/+1 counters on Some Card.",
        );
        assert!(
            maggots.contains("PutCounters { n: Twice(CountOf("),
            "{maggots}"
        );
        // Near misses: a clause that names the pass's object or player back
        // ("its controller", "that player") is one event per pass.
        let souls = bound(
            "Sorcery",
            "Destroy all creatures. For each creature destroyed this way, its controller creates a 1/1 white Spirit creature token with flying.",
        );
        assert!(souls.contains("ForEach { order: Leading"), "{souls}");
        let adeline = bound(
            "Creature",
            "Whenever you attack, for each opponent, create a 1/1 white Human creature token that's tapped and attacking that player.",
        );
        assert!(adeline.contains("ForEach { order: Leading"), "{adeline}");
    }

    #[test]
    fn that_player_or_that_permanents_controller_is_whichever_the_target_was() {
        let chain = bound(
            "Sorcery",
            "Some Card deals 3 damage to any target. Then that player or that permanent's controller may pay {R}{R}. If the player does, they may copy this spell and may choose a new target for that copy.",
        );
        assert!(
            chain.contains("May { who: OneOf([That, ControllerOf("),
            "{chain}"
        );
        // Near miss: only the controller is the other one; an owner is
        // not who a damaged permanent's player is.
        let owner = bound(
            "Sorcery",
            "Some Card deals 3 damage to any target. Then that player or that permanent's owner may pay {R}{R}.",
        );
        assert!(!owner.contains("OneOf"), "{owner}");
    }

    #[test]
    fn a_meld_of_two_attackers_enters_tapped_and_attacking() {
        let mishra = bound(
            "Creature",
            "Whenever you attack, draw a card. If Some Card and a creature named Phyrexian Dragon Engine are attacking, and you both own and control them, exile them, then meld them into Some Card, Lost to Phyrexia. It enters tapped and attacking.",
        );
        assert!(
            mishra.contains("alts: [[Type(\"creature\"), State(Attacking)]], kind: None, posts: [NamedCard(\"Phyrexian Dragon Engine\")]"),
            "{mishra}"
        );
        assert!(mishra.contains("OwnAndControl(["), "{mishra}");
        assert!(mishra.contains("tapped_and_attacking: true"), "{mishra}");
        // Near misses: controlling them is not owning and controlling them,
        // and a meld's permanent never enters attacking a named player.
        let control = bound(
            "Creature",
            "Whenever you attack, draw a card. If Some Card and a creature named Phyrexian Dragon Engine are attacking, and you control them, exile them, then meld them into Some Card, Lost to Phyrexia.",
        );
        assert!(!control.contains("OwnAndControl"), "{control}");
        let player = bound(
            "Creature",
            "Whenever you attack, draw a card. If you both own and control Some Card and a creature named Phyrexian Dragon Engine, exile them, then meld them into Some Card, Lost to Phyrexia. It enters tapped and attacking that player.",
        );
        assert!(!player.contains("tapped_and_attacking: true"), "{player}");
    }

    #[test]
    fn do_the_same_for_moves_all_of_the_other_kind_after() {
        let estrid = bound(
            "Sorcery",
            "Return all non-Aura enchantment cards from your graveyard to the battlefield, then do the same for Aura cards.",
        );
        assert!(
            estrid.contains("Move { what: Objects { quant: All, filter: Filter { alts: [[Subtype(\"aura\")]], kind: Some(Card), posts: [In(Graveyard(You))]"),
            "{estrid}"
        );
        // Near miss: "do the same" after a move of one card (Grim Captain's
        // Call) is each named kind in turn, not this reading.
        let one = bound(
            "Sorcery",
            "Return a Pirate card from your graveyard to your hand, then do the same for Vampire cards.",
        );
        assert!(!one.contains("Subtype(\"vampire\")"), "{one}");
    }

    #[test]
    fn the_other_after_the_pile_of_an_opponents_choice_is_the_rest_of_that_choice() {
        let glory = bound(
            "Sorcery",
            "Separate all creature cards in your graveyard into two piles. Exile the pile of an opponent's choice and return the other to the battlefield.",
        );
        assert!(
            glory.contains(
                "Performed { by: AnOpponent, effect: Choose(Objects(Objects { quant: Introduced(0)"
            ),
            "{glory}"
        );
        assert!(glory.contains("quant: Rest { of: 0 }"), "{glory}");
        assert!(!glory.contains("Unresolved"), "{glory}");
        // Near miss: with no "the other" after it, the pile of a player's
        // choice stays a described pile.
        let alone = bound(
            "Sorcery",
            "Separate all creature cards in your graveyard into two piles. Exile the pile of an opponent's choice.",
        );
        assert!(!alone.contains("Performed"), "{alone}");
    }

    #[test]
    fn they_after_that_player_or_controller_is_still_whichever_it_was() {
        let chain = bound(
            "Sorcery",
            "Some Card deals 3 damage to any target. Then that player or that permanent's controller may pay {R}{R}. If the player does, they may copy this spell and may choose a new target for that copy.",
        );
        assert!(
            chain.contains("IfYouDo([May { who: OneOf([That, ControllerOf("),
            "{chain}"
        );
        // Near miss: "that player" said before the two are named is the
        // targeted player alone; only a later one is carried.
        let before = bound(
            "Sorcery",
            "Some Card deals 3 damage to target player or planeswalker. That player discards a card. Then that player or that planeswalker's controller may pay {R}{R}.",
        );
        assert!(before.contains("Discard { who: That,"), "{before}");
    }

    #[test]
    fn the_first_and_second_chosen_type_name_the_two_choices_in_order() {
        let charm = bound(
            "Instant",
            "Choose a land type and a basic land type. Each land of the first chosen type becomes the second chosen type until end of turn.",
        );
        assert!(
            charm.contains("Choose(Two(LandType, BasicLandType))"),
            "{charm}"
        );
        assert!(charm.contains("posts: [OfNthChosenType(First)]"), "{charm}");
        assert!(
            charm.contains("types: [ChosenType(Some(Second))]"),
            "{charm}"
        );
        let terrain = bound("Enchantment", "Enchanted land is the chosen type.");
        assert!(terrain.contains("Is { what"), "{terrain}");
        assert!(terrain.contains("types: Chosen"), "{terrain}");
        // Near misses: "two" and "and" join only type choices, and no other
        // ordinal names a chosen type.
        let colors = bound("Instant", "Choose two colors.");
        assert!(!colors.contains("Two("), "{colors}");
        let color_and_type = bound(
            "Instant",
            "Choose a color and a basic land type. Each land you control becomes the chosen type until end of turn.",
        );
        assert!(!color_and_type.contains("Two("), "{color_and_type}");
        let third = bound(
            "Enchantment",
            "Basic lands of the first chosen type are the third chosen type.",
        );
        assert!(!third.contains("NthChosen"), "{third}");
    }

    #[test]
    fn a_face_down_and_a_face_up_pile_are_separated_by_the_player_who_looked() {
        let favor = bound(
            "Sorcery",
            "Target opponent looks at the top four cards of your library and separates them into a face-down pile and a face-up pile. Put one pile into your hand and the other into your graveyard.",
        );
        assert!(
            favor.contains("SeparatePiles { who: That, what: Objects { quant: Bound(0)"),
            "{favor}"
        );
        assert!(favor.contains("n: 2, faces: OneDown"), "{favor}");
        // Near miss: two face-down piles (Phyrexian Portal) are neither
        // shape.
        let portal = bound(
            "Sorcery",
            "Target opponent looks at the top ten cards of your library and separates them into two face-down piles.",
        );
        assert!(!portal.contains("SeparatePiles"), "{portal}");
    }
}

#[cfg(test)]
mod round_b114 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn those_in_branch() {
        // Clinging Mists ([those-in-branch]): the creatures the branch
        // tapped exist only in it.
        let mists = trees("Instant", "If you have 5 or less life, tap all attacking creatures. Those creatures don't untap during their controller's next untap step.");
        assert!(
            mists.contains("rule: DoesntUntapNext, dur: Permanent }] }] }"),
            "{mists}"
        );
        // Near miss: a target is chosen whatever the branch does, so the
        // sentence after it stays outside.
        let target = trees("Instant", "If you have 5 or less life, tap target creature. That creature doesn't untap during its controller's next untap step.");
        assert!(target.contains("] }, Restrict {"), "{target}");
        // Deadly Cover-Up's shuffle is the exiled card's owner's, in the
        // branch; a shuffle of a player named outside a branch stays out.
        let cover = trees("Sorcery", "If evidence was collected, exile a card from an opponent's graveyard. Then search its owner's graveyard, hand, and library for any number of cards with that name and exile them. That player shuffles.");
        assert!(cover.contains("Shuffle(That)] }] }] }"), "{cover}");
        let outside = trees("Sorcery", "Target player reveals their hand. If you control a Wizard, exile a card from your graveyard. That player shuffles.");
        assert!(outside.contains("] }, Shuffle(That)"), "{outside}");
    }

    #[test]
    fn instead_base_pt() {
        // Behind the Mask ([instead-base-pt]): the replacement says only the
        // base size, so the types still change.
        let mask = trees("Instant", "As an additional cost to cast this spell, you may collect evidence 6.\nUntil end of turn, target artifact or creature becomes an artifact creature with base power and toughness 4/3. If evidence was collected, it has base power and toughness 1/1 until end of turn instead.");
        assert!(
            mask.contains("pt: None, types: [Type(\"artifact\"), Type(\"creature\")]"),
            "{mask}"
        );
        assert!(mask.contains("dur: UntilEndOfTurn }, Instead {"), "{mask}");
        // Near miss: an "instead" that says the types again replaces the
        // whole change.
        let whole = trees("Instant", "Until end of turn, target artifact or creature becomes an artifact creature with base power and toughness 4/3. If this spell was kicked, it becomes a 1/1 artifact creature until end of turn instead.");
        assert!(!whole.contains("pt: None, types"), "{whole}");
    }

    #[test]
    fn those_spells_are_the_original_and_the_copy() {
        // Spinerock Tyrant ([those-spells-cast]).
        let tyrant = trees("Creature", "Whenever you cast an instant or sorcery spell with a single target, you may copy it. If you do, those spells gain wither. You may choose new targets for the copy.");
        assert!(
            tyrant.contains(
                "quant: Bounds([Bound(1), Bound(0)]), filter: Filter { alts: [], kind: Some(Spell)"
            ),
            "{tyrant}"
        );
        // Near miss: "the copy" is the copy alone.
        let copy = trees("Creature", "Whenever you cast an instant or sorcery spell with a single target, you may copy it. If you do, the copy gains wither.");
        assert!(!copy.contains("Bounds(["), "{copy}");
    }

    #[test]
    fn targeted_subject_it() {
        // Daru Spiritualist ([targeted-subject-it]): "it" is the creature
        // that became the target.
        let daru = trees("Creature", "Whenever a Cleric creature you control becomes the target of a spell or ability, it gets +0/+2 until end of turn.");
        assert!(daru.contains("bind: [Objects { quant: One, filter: Filter { alts: [[Subtype(\"cleric\"), Type(\"creature\")]]"), "{daru}");
        // Near miss: a spell said before the creature it targets is the
        // trigger's subject, and "it" is the spell.
        let cast = trees(
            "Creature",
            "Whenever you cast a spell that targets a creature you control, copy it.",
        );
        assert!(
            !cast.contains(
                "bind: [Objects { quant: One, filter: Filter { alts: [[Type(\"creature\")]]"
            ),
            "{cast}"
        );
    }

    #[test]
    fn targeted_subject_by_verb() {
        // Fabled Hero ([targeted-subject-it]): counters go on the creature
        // the spell targets, never on the spell.
        let hero = trees(
            "Creature",
            "Whenever you cast a spell that targets this creature, put a +1/+1 counter on it.",
        );
        assert!(
            hero.contains("PutCounters { n: N(1), kind: \"+1/+1\", on: Objects { quant: SelfRef"),
            "{hero}"
        );
        // Near miss: "copy it" copies the spell.
        let copy = trees(
            "Creature",
            "Whenever you cast a spell that targets this creature, copy it.",
        );
        assert!(
            !copy.contains(
                "quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }]"
            ),
            "{copy}"
        );
        assert!(copy.contains("Bound(0)"), "{copy}");
        // Dack Fayden's emblem: "those permanents" are what the spell
        // targets, bound where they are said.
        let dack = trees("Creature", "Whenever you cast a spell that targets one or more permanents, gain control of those permanents.");
        assert!(dack.contains("Let { bind: [Objects { quant: AtLeast(N(1)), filter: Filter { alts: [], kind: Some(Permanent)"), "{dack}");
        // Near miss: "that spell" is still the spell.
        let spell = trees(
            "Creature",
            "Whenever you cast a spell that targets one or more permanents, copy that spell.",
        );
        assert!(
            spell.contains(
                "Let { bind: [Objects { quant: One, filter: Filter { alts: [], kind: Some(Spell)"
            ),
            "{spell}"
        );
    }

    #[test]
    fn additional_steps() {
        // Obeka, Sphinx of the Second Sun, Full Throttle ([additional-steps]).
        let obeka = trees("Creature", "Whenever Some Card deals combat damage to a player, you get that many additional upkeep steps after this phase.");
        assert!(
            obeka.contains(
                "AdditionalSteps { who: Some(You), n: ThatMany, step: Upkeep, after: ThisPhase }"
            ),
            "{obeka}"
        );
        let sphinx = trees("Creature", "At the beginning of each of your postcombat main phases, there is an additional beginning phase after this phase.");
        assert!(
            sphinx.contains("AdditionalPhases { after: None, phases: [Beginning] }"),
            "{sphinx}"
        );
        let throttle = trees(
            "Instant",
            "After this main phase, there are two additional combat phases.",
        );
        assert!(throttle.contains("phases: [Combat, Combat]"), "{throttle}");
        // Near miss: no point to add the step after.
        let bare = trees(
            "Creature",
            "Whenever Some Card attacks, you get an additional upkeep step.",
        );
        assert!(!bare.contains("AdditionalSteps"), "{bare}");
    }

    #[test]
    fn with_keyword_or() {
        // Signal Pest ([with-keyword-or]).
        let pest = trees(
            "Creature",
            "This creature can't be blocked except by creatures with flying or reach.",
        );
        assert!(
            pest.contains("posts: [Either([WithKeyword(\"flying\"), WithKeyword(\"reach\")])]"),
            "{pest}"
        );
        // Near miss: "or" before a noun joins kinds, not keywords.
        let walls = trees(
            "Creature",
            "This creature can't be blocked except by creatures with flying or Walls.",
        );
        assert!(!walls.contains("Either"), "{walls}");
    }
}

#[cfg(test)]
mod round_b115 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn faces_dilemma() {
        // Seven of Nine, The Caretaker, Omenport Vigilante ([faces-dilemma]).
        let seven = trees("Creature", "Whenever you face a dilemma, draw a card.");
        assert!(seven.contains("When(FacesDilemma(You))"), "{seven}");
        let caretaker = trees(
            "Creature",
            "At the beginning of each end step, if you faced a dilemma this turn, draw a card.",
        );
        assert!(
            caretaker.contains("DidThisTurn(FacesDilemma(You))"),
            "{caretaker}"
        );
        let crime = trees(
            "Creature",
            "This creature has double strike as long as you've committed a crime this turn.",
        );
        assert!(crime.contains("DidThisTurn(CommitsCrime(You))"), "{crime}");
        // Near misses: another thing faced, another span of time.
        let choice = trees("Creature", "Whenever you face a choice, draw a card.");
        assert!(!choice.contains("FacesDilemma"), "{choice}");
        let game = trees(
            "Creature",
            "At the beginning of each end step, if you faced a dilemma, draw a card.",
        );
        assert!(!game.contains("FacesDilemma"), "{game}");
    }

    #[test]
    fn creature_types_among() {
        // Starfleet Academy, Saavik ([creature-types-among]).
        let saavik = trees("Creature", "When Some Card enters, it deals X damage to target creature an opponent controls, where X is the number of creature types among non-Borg creatures you control.");
        assert!(saavik.contains("x: NumberOfCreatureTypes(Objects { quant: Plural, filter: Filter { alts: [[Non(\"borg\"), Type(\"creature\")]]"), "{saavik}");
        // Near miss: creature cards among cards are objects counted.
        let cards = trees("Instant", "Target creature gets +X/+X until end of turn, where X is the number of creature cards among cards in your graveyard.");
        assert!(!cards.contains("NumberOfCreatureTypes"), "{cards}");
    }

    #[test]
    fn nth_from_top_or_bottom() {
        // Temporal Cleansing ([nth-from-top-or-bottom]).
        let cleansing = trees("Sorcery", "The owner of target nonland permanent puts it into their library second from the top or on the bottom.");
        assert!(
            cleansing.contains("Performed { by: OwnerOf("),
            "{cleansing}"
        );
        assert!(
            cleansing.contains("to: OwnersLibraryNthFromTop(2)"),
            "{cleansing}"
        );
        assert!(cleansing.contains("to: OwnersLibraryBottom"), "{cleansing}");
        // Near miss: a player who is not named as the owner.
        let player = trees("Sorcery", "Target player puts target creature they control into their library second from the top or on the bottom.");
        assert!(!player.contains("OwnersLibraryNthFromTop"), "{player}");
    }

    #[test]
    fn for_each_card_type() {
        // Kefka, Polluted Cistern ([for-each-card-type]).
        let kefka = trees("Creature", "Whenever Some Card attacks, each player discards a card. Then you draw a card for each card type among cards discarded this way.");
        assert!(
            kefka.contains("Repeat { times: NumberOfCardTypes("),
            "{kefka}"
        );
        let cistern = trees("Enchantment", "Whenever one or more cards are put into your graveyard from your library, each opponent loses 1 life for each card type among those cards.");
        assert!(
            cistern.contains("LoseLife { who: EachOpponent, n: NumberOfCardTypes("),
            "{cistern}"
        );
        // Near miss: cards among them are objects, not types.
        let cards = trees("Creature", "Whenever Some Card attacks, each player discards a card. Then you draw a card for each card among cards discarded this way.");
        assert!(!cards.contains("NumberOfCardTypes"), "{cards}");
    }
}

#[cfg(test)]
mod round_b116 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn named_token_it_has() {
        // Sparkspitter, Rite of the Raging Storm ([token-has-quoted]).
        let spark = trees("Creature", "{R}, {T}, Discard a card: Create a 3/1 red Elemental creature token named Spark Elemental. It has trample, haste, and \"At the beginning of the end step, sacrifice this token.\"");
        assert!(spark.contains("name: \"Spark Elemental\""), "{spark}");
        assert!(spark.contains("keywords: [Keyword { name: \"trample\", param: None }, Keyword { name: \"haste\", param: None }], abilities: [Triggered"), "{spark}");
        // Nahiri, the Lithomancer: a keyword after the quoted ability.
        let blade = trees("Legendary Planeswalker", "−10: Create a colorless Equipment artifact token named Stoneforged Blade. It has indestructible, \"Equipped creature gets +5/+5 and has double strike,\" and equip {0}.");
        assert!(
            blade.contains("name: \"equip\", param: Some(Cost("),
            "{blade}"
        );
        // Triskelavus: "with flying. It has "…"" adds to the keywords.
        let trisk = trees("Creature", "{1}: Create a 1/1 colorless Triskelavite artifact creature token with flying. It has \"Sacrifice this token: This token deals 1 damage to any target.\"");
        assert!(
            trisk.contains(
                "keywords: [Keyword { name: \"flying\", param: None }], abilities: [Activated"
            ),
            "{trisk}"
        );
        // Near miss: the creation is not the clause before the sentence, so
        // "It has" is no part of the token.
        let draw = trees(
            "Creature",
            "{R}, {T}: Create a 3/1 red Elemental creature token, then draw a card. It has haste.",
        );
        assert!(!draw.contains("Create {"), "{draw}");
    }

    #[test]
    fn your_opponents_zones() {
        // Consuming Aberration, Enemy of Enlightenment ([your-opponents-zones]).
        let aberration = trees("Creature", "Some Card's power and toughness are each equal to the number of cards in your opponents' graveyards.");
        assert!(
            aberration.contains("In(Graveyard(EachOpponent))"),
            "{aberration}"
        );
        let enemy = trees(
            "Creature",
            "This creature gets -1/-1 for each card in your opponents' hands.",
        );
        assert!(enemy.contains("In(Hand(EachOpponent))"), "{enemy}");
        // Near miss: one opponent's graveyard is not each opponent's.
        let one = trees(
            "Creature",
            "This creature gets +1/+1 for each card in your opponent's graveyard.",
        );
        assert!(!one.contains("EachOpponent"), "{one}");
    }

    #[test]
    fn next_spell_flash() {
        // Quicken ([next-spell-flash]).
        let quicken = trees(
            "Sorcery",
            "The next sorcery spell you cast this turn can be cast as though it had flash.",
        );
        assert!(
            quicken
                .contains("May { who: You, then: [CastAsThoughFlash { what: Objects { quant: Next"),
            "{quicken}"
        );
        // Near miss: a subject that is not the next spell cast.
        let card = trees(
            "Sorcery",
            "The creature card in your hand can be cast as though it had flash.",
        );
        assert!(!card.contains("CastAsThoughFlash"), "{card}");
    }

    #[test]
    fn each_deal_their_power() {
        // Allies at Last ([each-deal-their-power]).
        let allies = trees("Instant", "Up to two target creatures you control each deal damage equal to their power to target creature an opponent controls.");
        assert!(
            allies.contains("n: PowerOf(Objects { quant: Itself"),
            "{allies}"
        );
        // Near miss: one target is no set of sources.
        let one = trees("Instant", "Target creature you control each deal damage equal to their power to target creature an opponent controls.");
        assert!(!one.contains("PowerOf"), "{one}");
    }

    #[test]
    fn per_its_colors() {
        // Knight of New Alara, Manaforce Mace ([per-its-colors]).
        let knight = trees(
            "Creature",
            "Each other multicolored creature you control gets +1/+1 for each of its colors.",
        );
        assert!(
            knight.contains("per: Some(NumberOfColors(ColorsOf(Objects { quant: Itself"),
            "{knight}"
        );
        let mace = trees(
            "Artifact",
            "Equipped creature gets +1/+1 for each basic land type among lands you control.",
        );
        assert!(mace.contains("per: Some(NumberOfBasicLandTypes("), "{mace}");
        // Near miss: "their colors" is not the one object's own.
        let their = trees(
            "Creature",
            "Each other multicolored creature you control gets +1/+1 for each of their colors.",
        );
        assert!(!their.contains("NumberOfColors"), "{their}");
        // Ramos, Breathe Your Last: the verb's own amount.
        let ramos = trees("Creature", "Whenever you cast a spell, put a +1/+1 counter on Some Card for each of that spell's colors.");
        assert!(
            ramos.contains("PutCounters { n: NumberOfColors(ColorsOf(Objects { quant: Bound(0)"),
            "{ramos}"
        );
        // Near miss: a pump has no amount to scale (Might of the Nephilim).
        let might = trees(
            "Instant",
            "Target creature gets +2/+2 until end of turn for each of its colors.",
        );
        assert!(!might.contains("NumberOfColors"), "{might}");
    }

    #[test]
    fn toughness_equal_to() {
        // People of the Woods ([toughness-equal-to]).
        let people = trees(
            "Creature",
            "Some Card's toughness is equal to the number of Forests you control.",
        );
        assert!(
            people.contains("SetToughness { what: Objects { quant: SelfRef"),
            "{people}"
        );
        // Near miss: a duration makes it no characteristic-defining ability.
        let turn = trees("Creature", "Some Card's toughness is equal to the number of Forests you control until end of turn.");
        assert!(!turn.contains("SetToughness"), "{turn}");
    }

    #[test]
    fn step_and_whenever() {
        // Shrine of Loyal Legions ([when-and-at]).
        let shrine = trees("Artifact", "At the beginning of your upkeep and whenever you cast a white spell, put a charge counter on this artifact.");
        assert!(shrine.contains("trigger: WhenAndAt(Casts {"), "{shrine}");
        // Near miss: a second step is no event.
        let steps = trees("Artifact", "At the beginning of your upkeep and your draw step, put a charge counter on this artifact.");
        assert!(!steps.contains("WhenAndAt"), "{steps}");
    }

    #[test]
    fn cards_drawn_this_turn() {
        // Niko Aris, Inspired Fire ([for-each-card-drawn]).
        let niko = trees("Planeswalker", "−1: Some Card deals 2 damage to target tapped creature for each card you've drawn this turn.");
        assert!(niko.contains("n: Twice(CardsDrawnThisTurn(You))"), "{niko}");
        let fire = trees(
            "Instant",
            "This spell costs {1} less to cast for each card you've drawn this turn.",
        );
        assert!(fire.contains("per: CardsDrawnThisTurn(You)"), "{fire}");
        // Near miss: a pump has no amount to scale.
        let pump = trees(
            "Instant",
            "Target creature gets +1/+0 until end of turn for each card you've drawn this turn.",
        );
        assert!(!pump.contains("CardsDrawnThisTurn"), "{pump}");
    }

    #[test]
    fn bands_with_other() {
        // Cathedral of Serra ([bands-with-other]).
        let cathedral = trees(
            "Land",
            "White legendary creatures you control have \"bands with other legendary creatures.\"",
        );
        assert!(
            cathedral.contains(
                "Keyword { name: \"bands with other\", param: Some(Objects(Objects { quant: Plural"
            ),
            "{cathedral}"
        );
        // Near miss: the quality said in the singular.
        let one = trees(
            "Land",
            "White legendary creatures you control have \"bands with other legendary creature.\"",
        );
        assert!(!one.contains("bands with other"), "{one}");
    }

    #[test]
    fn until_your_next_upkeep() {
        // Erhnam Djinn ([until-your-next-upkeep]).
        let djinn = trees("Creature", "At the beginning of your upkeep, target non-Wall creature an opponent controls gains forestwalk until your next upkeep.");
        assert!(djinn.contains("dur: UntilYourNextUpkeep"), "{djinn}");
        // Near miss: another step of your next turn.
        let draw = trees("Creature", "At the beginning of your upkeep, target non-Wall creature an opponent controls gains forestwalk until your next draw step.");
        assert!(!draw.contains("UntilYourNext"), "{draw}");
    }

    #[test]
    fn tapped_and_attacking_first() {
        // U.S.S. Stargazer, Pugnacious Pugilist ([tokens-attacking-unnamed]).
        let pugilist = trees("Creature", "Whenever this creature attacks, create a tapped and attacking 1/1 red Devil creature token with \"When this token dies, it deals 1 damage to any target.\"");
        assert!(
            pugilist.contains("tapped: true")
                && pugilist.contains("attacking: Some(ControllerChooses)"),
            "{pugilist}"
        );
        // Near miss: "attacking" with no "tapped" before it.
        let untapped = trees(
            "Creature",
            "Whenever this creature attacks, create an attacking 1/1 red Devil creature token.",
        );
        assert!(!untapped.contains("attacking: Some"), "{untapped}");
        // Near miss: attacking said twice, once before and once after.
        let twice = trees("Creature", "Whenever this creature attacks, create a tapped and attacking 1/1 red Devil creature token that's attacking that player.");
        assert!(!twice.contains("attacking: Some"), "{twice}");
    }

    #[test]
    fn not_begun_extra_turn() {
        // H.M.S. Bounty ([not-begun-extra-turn]).
        let bounty = trees("Artifact — Spacecraft", "Whenever Some Card deals combat damage to a player, draw a card. If you control a Whale and haven't begun an extra turn this game, take an extra turn after this one.");
        assert!(
            bounty.contains("Not(DidThisGame(BeginsExtraTurn(You)))") && bounty.contains("And(["),
            "{bounty}"
        );
        // Near miss: the first condition is not said of "you", so no "you"
        // is dropped.
        let other = trees("Artifact — Spacecraft", "Whenever Some Card deals combat damage to a player, draw a card. If a Whale is attacking and haven't begun an extra turn this game, take an extra turn after this one.");
        assert!(!other.contains("BeginsExtraTurn"), "{other}");
    }

    #[test]
    fn station_rows_outside_the_corpus() {
        // Candela, Aegis of Adagia and Land Station, both outside the
        // Vintage corpus: their last line is part of the striation above it
        // ([station-striation]).
        let candela = trees("Legendary Artifact — Spacecraft", "Station\n8+ | Flying\nWhenever Some Card deals combat damage to a player, you may put a creature card with mana value 3 or less from your hand onto the battlefield.");
        assert_eq!(
            candela.matches("Station { at_least: 8").count(),
            2,
            "{candela}"
        );
        let land = trees("Artifact — Spacecraft", "Station (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 10+.)\n10+ | Flying\nThis creature gets +1/+1 for each basic land you control.");
        assert_eq!(land.matches("Station { at_least: 10").count(), 2, "{land}");
    }

    #[test]
    fn spend_this_mana() {
        // Jaya Ballard, Geosurge, Automated Artificer ([spend-this-mana]).
        let jaya = trees(
            "Legendary Planeswalker — Jaya",
            "+1: Add {R}{R}{R}. Spend this mana only to cast instant or sorcery spells.",
        );
        assert!(jaya.contains("Loyalty { change: N(1), effect: [AddMana(Symbols(Mana([\"R\", \"R\", \"R\"]))), SpendOnly { uses: [Cast("), "{jaya}");
        let geosurge = trees(
            "Sorcery",
            "Add {R}{R}{R}{R}{R}{R}{R}. Spend this mana only to cast artifact or creature spells.",
        );
        assert!(
            geosurge.contains("Spell([AddMana(") && geosurge.contains("SpendOnly { uses: [Cast("),
            "{geosurge}"
        );
        let artificer = trees(
            "Artifact Creature — Dwarf Artificer",
            "{T}: Add {C}. Spend this mana only to activate an ability or cast an artifact spell.",
        );
        assert!(
            artificer.contains("SpendOnly { uses: [ActivateAny, Cast("),
            "{artificer}"
        );
        // Near miss: a rule that doesn't end its sentence is no rule "or" an
        // effect.
        let or_draw = trees(
            "Artifact Creature — Dwarf Artificer",
            "{T}: Add {C}. Spend this mana only to cast an artifact spell or draw a card.",
        );
        assert!(!or_draw.contains("SpendOnly"), "{or_draw}");
    }

    #[test]
    fn spend_special_uses() {
        // Freya Crescent, Adarkar Unicorn, Overgrown Zealot, Karfell
        // Harbinger ([spend-special-uses]).
        let freya = trees("Legendary Creature — Rat Dragoon", "{T}: Add {R}. Spend this mana only to cast an Equipment spell or activate an equip ability.");
        assert!(freya.contains("ActivateKeyword(Equip)"), "{freya}");
        let unicorn = trees(
            "Creature — Unicorn",
            "{T}: Add {U} or {C}{U}. Spend this mana only to pay cumulative upkeep costs.",
        );
        assert!(unicorn.contains("uses: [CumulativeUpkeep]"), "{unicorn}");
        let zealot = trees(
            "Creature — Elf Druid",
            "{T}: Add two mana of any one color. Spend this mana only to turn permanents face up.",
        );
        assert!(zealot.contains("TurnFaceUp(Objects"), "{zealot}");
        let karfell = trees("Creature — Human Warrior", "{T}: Add {U}. Spend this mana only to foretell a card from your hand or cast an instant or sorcery spell.");
        assert!(karfell.contains("Foretell(Objects"), "{karfell}");
        // Near misses: another keyword's ability, and turning face down.
        let boast = trees(
            "Creature — Elf Druid",
            "{T}: Add {R}. Spend this mana only to activate a boast ability.",
        );
        assert!(!boast.contains("ActivateKeyword"), "{boast}");
        let down = trees(
            "Creature — Elf Druid",
            "{T}: Add {U}. Spend this mana only to turn permanents face down.",
        );
        assert!(!down.contains("TurnFaceUp"), "{down}");
    }

    #[test]
    fn spell_copy_except() {
        // Storm of Saruman ([spell-copy-except]).
        let storm = trees("Legendary Enchantment", "Whenever you cast your second spell each turn, copy it, except the copy isn't legendary. You may choose new targets for the copy.");
        assert!(
            storm.contains("except: [IsNot([Supertype(\"legendary\")])]"),
            "{storm}"
        );
        // Near miss: an exception with its own condition (Double Major).
        let double = trees("Instant", "Copy target creature spell you control, except it isn't legendary if the spell is legendary.");
        assert!(!double.contains("Copy {"), "{double}");
    }

    #[test]
    fn copy_also_is_again() {
        // The Cloning of Shredder ([copy-also-is-again]).
        let saga = trees("Sorcery", "Create a token that's a copy of target creature you control, except it isn't legendary and is a Mutant in addition to its other types.");
        assert!(saga.contains("AlsoIs([Subtype(\"mutant\")])"), "{saga}");
        // Near miss: "and is a Mutant" with no "in addition".
        let bare = trees("Sorcery", "Create a token that's a copy of target creature you control, except it isn't legendary and is a Mutant.");
        assert!(!bare.contains("AlsoIs"), "{bare}");
    }

    #[test]
    fn keyword_cost_paid() {
        // Latchkey Faerie, Crush of Tentacles ([keyword-cost-paid]).
        let faerie = trees(
            "Creature — Faerie Rogue",
            "When this creature enters, if its prowl cost was paid, draw a card.",
        );
        assert!(faerie.contains("KeywordCostPaid(\"prowl\")"), "{faerie}");
        let crush = trees("Sorcery", "Return all nonland permanents to their owners' hands. If this spell's surge cost was paid, create an 8/8 blue Octopus creature token.");
        assert!(crush.contains("KeywordCostPaid(\"surge\")"), "{crush}");
        // Near misses: a word no keyword, and a cost paid this turn (Karai).
        let blue = trees(
            "Creature — Faerie Rogue",
            "When this creature enters, if its blue cost was paid, draw a card.",
        );
        assert!(!blue.contains("KeywordCostPaid"), "{blue}");
        let turn = trees(
            "Creature — Faerie Rogue",
            "When this creature enters, if its sneak cost was paid this turn, draw a card.",
        );
        assert!(!turn.contains("KeywordCostPaid"), "{turn}");
        // Near miss: kicker is a keyword whose cost is an additional one,
        // said "was kicked" (`WasKicked`).
        let kicker = trees(
            "Creature — Faerie Rogue",
            "When this creature enters, if its kicker cost was paid, draw a card.",
        );
        assert!(!kicker.contains("KeywordCostPaid"), "{kicker}");
    }

    #[test]
    fn a_line_that_breaks_reads_its_gendered_pronouns_as_the_card() {
        // Storm, Queen of Wakanda ([gendered-pronoun]): "her power" is the
        // card's, never the attacking creature's.
        let storm = trees(
            "Legendary Creature — Human Mutant Hero",
            "Whenever a creature with flying attacks you, Some Card deals damage equal to her power to that creature.",
        );
        assert!(
            storm.contains("n: PowerOf(Objects { quant: SelfRef"),
            "{storm}"
        );
        // Near miss: a line that never names the card keeps "her" as
        // printed, so Liliana's Defeat's controller is not this spell's.
        let defeat = trees(
            "Sorcery",
            "Destroy target black creature or black planeswalker. If that permanent was a Liliana planeswalker, her controller loses 3 life.",
        );
        assert!(
            !defeat.contains("ControllerOf(Objects { quant: SelfRef"),
            "{defeat}"
        );
        // Counters on the subject and a copy's exceptions are said of "it".
        let cap = trees(
            "Legendary Creature — Human Soldier Hero",
            "As long as Some Card has a shield counter on him, you and other Heroes you control have hexproof.",
        );
        assert!(
            cap.contains("HasCounter { what: Objects { quant: SelfRef"),
            "{cap}"
        );
        let oko = trees(
            "Legendary Creature — Elf Druid",
            "At the beginning of combat on your turn, Some Card becomes a copy of up to one target creature you control until end of turn, except he has hexproof.",
        );
        assert!(
            oko.contains("except: [Has { keywords: [Keyword { name: \"hexproof\""),
            "{oko}"
        );
        // Near miss: "put a +1/+1 counter on her" after a target is the
        // card, never "it", the target said last (Irma).
        let irma = trees(
            "Legendary Creature — Human Mutant Hero",
            "At the beginning of combat on your turn, Some Card becomes a copy of up to one other target creature you control, except her name is Some Card and she has this ability. Then put a +1/+1 counter on her.",
        );
        assert!(
            irma.contains("PutCounters { n: N(1), kind: \"+1/+1\", on: Objects { quant: SelfRef"),
            "{irma}"
        );
    }

    #[test]
    fn another_player_creates_a_copy() {
        // Echocasting Symposium, Dual Nature ([player-creates-copy]).
        let echo = trees(
            "Instant",
            "Target player creates a token that's a copy of target creature you control.",
        );
        assert!(
            echo.contains("Performed { by: Target, effect: CreateCopy { n: N(1)"),
            "{echo}"
        );
        let dual = trees(
            "Enchantment",
            "Whenever a nontoken creature enters, its controller creates a token that's a copy of that creature.",
        );
        assert!(
            dual.contains("Performed { by: ControllerOf(Objects { quant: Bound(0)")
                && dual.contains("effect: CreateCopy"),
            "{dual}"
        );
        // Near miss: "you create" is the plain CreateCopy, whose creator is
        // the controller already; no Performed by you.
        let you = trees(
            "Sorcery",
            "You create a token that's a copy of target creature you control.",
        );
        assert!(
            you.contains("CreateCopy") && !you.contains("Performed"),
            "{you}"
        );
    }

    #[test]
    fn unspent_mana_becomes_and_counts() {
        // Kruphix, Ozai, Omnath, Locus of Mana ([unspent-mana-becomes]).
        let kruphix = trees(
            "Legendary Enchantment Creature — God",
            "If you would lose unspent mana, that mana becomes colorless instead.",
        );
        assert!(
            kruphix.contains(
                "Replacement { event: LosesUnspentMana(You), instead: [ManaBecomes(Colorless)] }"
            ),
            "{kruphix}"
        );
        let ozai = trees(
            "Legendary Creature — Human Noble",
            "If you would lose unspent mana, that mana becomes red instead.",
        );
        assert!(ozai.contains("ManaBecomes(Color(Red))"), "{ozai}");
        let omnath = trees(
            "Legendary Creature — Elemental",
            "Some Card gets +1/+1 for each unspent green mana you have.",
        );
        assert!(
            omnath.contains("per: Some(UnspentMana { who: You, color: Some(Green) })"),
            "{omnath}"
        );
        let six = trees(
            "Legendary Creature — Human Noble",
            "Some Card has flying as long as you have six or more unspent mana.",
        );
        assert!(
            six.contains(
                "cond: AmountIs { n: UnspentMana { who: You, color: None }, op: Ge, value: N(6) }"
            ),
            "{six}"
        );
        // Near misses: mana becomes one type, never "multicolored"; and
        // "colorless" mana is not a color of unspent mana counted here.
        let multi = trees(
            "Artifact",
            "If you would lose unspent mana, that mana becomes multicolored instead.",
        );
        assert!(!multi.contains("ManaBecomes"), "{multi}");
        let colorless = trees(
            "Creature — Elemental",
            "Some Card gets +1/+1 for each unspent colorless mana you have.",
        );
        assert!(!colorless.contains("UnspentMana"), "{colorless}");
    }

    #[test]
    fn attacking_alone_is_a_state() {
        // Dream Prowler, Viper, Cruel Conspirator, Security Bypass
        // ([attacking-alone]).
        let prowler = trees(
            "Creature — Human Wizard",
            "This creature can't be blocked as long as it's attacking alone.",
        );
        assert!(prowler.contains("State(AttackingAlone)"), "{prowler}");
        let viper = trees(
            "Legendary Creature — Human Villain",
            "{B}: Target creature that's attacking alone gets +1/+1 until end of turn.",
        );
        assert!(
            viper.contains("posts: [ThatIs(Filter { alts: [[State(AttackingAlone)]]"),
            "{viper}"
        );
        // "that's attacking" without "alone" stays the attacking post.
        let attacking = trees(
            "Legendary Creature — Human Villain",
            "{B}: Target creature that's attacking gets +1/+1 until end of turn.",
        );
        assert!(
            attacking.contains("Attacking") && !attacking.contains("AttackingAlone"),
            "{attacking}"
        );
        // Near miss: "attacking alone" said after the noun with no verb of
        // being is not read as the state.
        let bare = trees("Enchantment", "Each creature attacking alone gets +1/+0.");
        assert!(!bare.contains("AttackingAlone"), "{bare}");
    }

    #[test]
    fn all_creature_types_is_every_creature_type() {
        // Stalactite Dagger, Blades of Velis Vel, Faceless Haven
        // ([all-creature-types]).
        let dagger = trees(
            "Artifact — Equipment",
            "Equipped creature gets +1/+1 and is all creature types.",
        );
        assert!(dagger.contains("types: EveryCreatureType"), "{dagger}");
        let blades = trees(
            "Kindred Instant — Shapeshifter",
            "Up to two target creatures each get +2/+0 and gain all creature types until end of turn.",
        );
        assert!(
            blades.contains("AlsoIs { what: Objects { quant: Bound(0)")
                && blades.contains("types: EveryCreatureType, dur: UntilEndOfTurn"),
            "{blades}"
        );
        let haven = trees(
            "Snow Land",
            "{S}{S}{S}: This land becomes a 4/3 creature with vigilance and all creature types until end of turn. It's still a land.",
        );
        assert!(
            haven.contains("gains: [Keyword { name: \"vigilance\", param: None }]")
                && haven.contains("types: EveryCreatureType"),
            "{haven}"
        );
        // Near miss: the pump and the types share one duration, so with
        // none said the pair is not read.
        let none = trees(
            "Instant",
            "Target creature gets +1/+1 and gains all creature types.",
        );
        assert!(!none.contains("EveryCreatureType"), "{none}");
    }

    #[test]
    fn half_the_objects_rounded() {
        // Lord Xander, the Collector, Zodiark, Umbral God ([half-the-objects]).
        let discard = trees(
            "Legendary Creature — Vampire Demon Noble",
            "When Some Card enters, target opponent discards half the cards in their hand, rounded down.",
        );
        assert!(
            discard.contains("Discard { who: TargetOpponent, what: Objects { quant: N(Half { of: CountOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Card), posts: [In(Hand(That))]"),
            "{discard}"
        );
        let zodiark = trees(
            "Legendary Creature — God",
            "When Some Card enters, each player sacrifices half the non-God creatures they control of their choice, rounded down.",
        );
        assert!(
            zodiark.contains("posts: [Controller(That)], or: None } }), round_up: false })")
                && zodiark.contains("posts: [Controller(That), ChosenBy(That)]"),
            "{zodiark}"
        );
        // Near miss: a half with no rounding said is not read (CR 107.1a
        // needs the direction).
        let unrounded = trees(
            "Sorcery",
            "Target player sacrifices half the permanents they control of their choice.",
        );
        assert!(!unrounded.contains("Half"), "{unrounded}");
    }

    #[test]
    fn strike_counters_are_one_kind() {
        // Heightened Reflexes, Avenging Huntbonder ([keyword-counter-two-words]).
        let reflexes = trees(
            "Instant",
            "Target creature gets +1/+0 until end of turn. Put a first strike counter on it.",
        );
        assert!(
            reflexes.contains("PutCounters { n: N(1), kind: \"first strike\""),
            "{reflexes}"
        );
        let mai = trees(
            "Legendary Creature — Human Ninja",
            "{3}: Put a double strike counter on Some Card.",
        );
        assert!(mai.contains("kind: \"double strike\""), "{mai}");
        // Near miss: no other word before "strike" names a keyword counter
        // (CR 122.1b).
        let triple = trees("Instant", "Put a triple strike counter on target creature.");
        assert!(!triple.contains("triple strike"), "{triple}");
    }

    #[test]
    fn this_combat_is_a_duration() {
        // Ma Chao, Western Warrior, Forgestoker Dragon ([this-combat-duration]).
        let chao = trees(
            "Legendary Creature — Human Soldier",
            "Whenever Some Card attacks alone, it can't be blocked this combat.",
        );
        assert!(
            chao.contains("rule: CantBeBlocked, dur: ThisCombat"),
            "{chao}"
        );
        // Near miss: "attacks this combat if able" is the requirement's own
        // span, read by its rule before any duration.
        let heavy = trees(
            "Creature — Goblin",
            "At the beginning of combat on your turn, create a 1/1 red Goblin creature token. That token attacks this combat if able.",
        );
        assert!(
            heavy.contains("rule: AttacksThisCombat(None), dur: Permanent"),
            "{heavy}"
        );
    }

    #[test]
    fn attacks_or_blocks_this_combat_if_able() {
        // Howlsquad Heavy, Fighter Class ([this-combat-if-able]).
        let heavy = trees(
            "Creature — Goblin Warrior",
            "At the beginning of combat on your turn, create a 1/1 red Goblin creature token. That token attacks this combat if able.",
        );
        assert!(heavy.contains("rule: AttacksThisCombat(None)"), "{heavy}");
        let dead = trees(
            "Creature — Zombie",
            "At the beginning of combat on your turn, choose an opponent at random. This creature attacks that player this combat if able.",
        );
        assert!(
            dead.contains("rule: AttacksThisCombat(Some(That))"),
            "{dead}"
        );
        let class = trees(
            "Enchantment — Class",
            "Whenever a creature you control attacks, up to one target creature blocks it this combat if able.",
        );
        assert!(
            class.contains("rule: BlocksThisCombat(Some(Objects { quant: Bound(0)"),
            "{class}"
        );
        // Near miss: "this turn" stays the turn's requirement.
        let turn = trees("Instant", "Target creature blocks this turn if able.");
        assert!(
            turn.contains("BlocksThisTurn(None)") && !turn.contains("ThisCombat"),
            "{turn}"
        );
    }

    #[test]
    fn unless_you_tap_an_untapped_permanent() {
        // Command Bridge ([unless-tap]).
        let bridge = trees(
            "Land",
            "When this land enters, sacrifice it unless you tap an untapped permanent you control.",
        );
        assert!(bridge.contains("cost: [TapUntapped(Objects { quant: One, filter: Filter { alts: [[State(Untapped)]]"), "{bridge}");
        // Near miss: a tap of a permanent the text doesn't say is untapped
        // is no cost this reads.
        let tapped = trees(
            "Land",
            "When this land enters, sacrifice it unless you tap a permanent you control.",
        );
        assert!(!tapped.contains("TapUntapped"), "{tapped}");
    }

    #[test]
    fn if_it_was_cast_is_a_condition_of_the_object() {
        // Mirror of Life Trapping ([was-cast]): the entering creature was
        // cast, and "all other" cards exiled with it are other than it.
        let mirror = trees(
            "Artifact",
            "Whenever a creature enters, if it was cast, exile it, then return all other permanent cards exiled with Some Card to the battlefield under their owners' control.",
        );
        assert!(
            mirror.contains("WasCast(Objects { quant: Bound(0)")
                && mirror.contains("OtherThan(Objects { quant: Bound(0)"),
            "{mirror}"
        );
        // Near miss: "was cast" that goes on says more, and is no bare
        // `WasCast`.
        let using = trees(
            "Creature — Spider Hero",
            "When this creature enters, if it was cast using web-slinging, draw a card.",
        );
        assert!(
            using.contains("CastUsing {") && !using.contains("WasCast("),
            "{using}"
        );
    }

    #[test]
    fn the_exiled_cards_of_a_linked_line_are_every_card_it_exiled() {
        // The Spot, Living Portal ([linked-exiled-all]). As bound, before
        // the return rule of [exiled-with-it] (b125) makes it every card
        // exiled with it.
        let bound = |type_line: &str, text: &str| {
            let face = Face {
                name: "Some Card",
                type_line,
                text,
            };
            let mut read = read_face_pointers(&face, "Some Card");
            binders::bind(&mut read, face.type_line);
            format!(
                "{:?}",
                read.iter()
                    .map(|l| l.parsed.as_ref().ok())
                    .collect::<Vec<_>>()
            )
        };
        let text = "When Some Card enters, exile up to one target nonland permanent and up to one target nonland permanent card from a graveyard.\nWhen Some Card dies, put him on the bottom of his owner's library. If you do, return the exiled cards to their owners' hands.";
        let spot = bound("Legendary Creature — Human Villain", text);
        assert!(
            spot.contains(
                "Bounds([LinkedBound { line: 0, binder: 0 }, LinkedBound { line: 0, binder: 1 }])"
            ),
            "{spot}"
        );
        let all = trees("Legendary Creature — Human Villain", text);
        assert!(
            all.contains(
                "quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith("
            ) && !all.contains("LinkedBound"),
            "{all}"
        );
        // Near miss: a linked line that exiles one object leaves one.
        let one = bound(
            "Legendary Creature — Human Villain",
            "When Some Card enters, exile up to one target nonland permanent.\nWhen Some Card dies, put him on the bottom of his owner's library. If you do, return the exiled cards to their owners' hands.",
        );
        assert!(
            !one.contains("Bounds(") && one.contains("LinkedBound"),
            "{one}"
        );
    }
}

#[cfg(test)]
mod round_b121 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn a_next_time_shields_that_many_is_the_shields_own() {
        // Ria Ivor, Bane of Bladehold ([shield-rest]).
        let ria = trees(
            "Legendary Creature — Phyrexian Knight",
            "At the beginning of combat on your turn, the next time target creature would deal combat damage to one or more players this combat, prevent that damage. If damage is prevented this way, create that many 1/1 colorless Phyrexian Mite artifact creature tokens with toxic 1 and \"This token can't block.\"",
        );
        assert!(
            ria.contains(
                "then: [PreventThatDamage, If { order: Leading, cond: DamagePreventedThisWay"
            ),
            "{ria}"
        );
        // Near miss: a rest that counts nothing prevented stays the
        // ability's own If.
        let one = trees(
            "Legendary Creature — Phyrexian Knight",
            "At the beginning of combat on your turn, the next time target creature would deal combat damage to one or more players this combat, prevent that damage. If damage is prevented this way, create a 1/1 colorless Phyrexian Mite artifact creature token.",
        );
        assert!(
            one.contains(
                "then: [PreventThatDamage] }, If { order: Leading, cond: DamagePreventedThisWay"
            ),
            "{one}"
        );
        // Near miss: another condition stays the ability's too.
        let other = trees(
            "Legendary Creature — Phyrexian Knight",
            "At the beginning of combat on your turn, the next time target creature would deal combat damage to one or more players this combat, prevent that damage. If you control an artifact, create that many 1/1 colorless Phyrexian Mite artifact creature tokens.",
        );
        assert!(
            other.contains("then: [PreventThatDamage] }, If { order: Leading, cond: "),
            "{other}"
        );
    }

    #[test]
    fn scried_or_surveilled_this_turn() {
        // Proctor of Potential, Surveillance Phantasm ([scried-this-turn]).
        let proctor = trees(
            "Creature — Human Wizard",
            "{W}{U}: Return this card from your graveyard to the battlefield with a finality counter on it. Activate only if you've scried or surveilled this turn.",
        );
        assert!(
            proctor.contains("DidThisTurn(Or([Performs { who: You, action: \"scry\" }, Performs { who: You, action: \"surveil\" }]))"),
            "{proctor}"
        );
        let agent = trees(
            "Creature — Human Rogue",
            "As long as you've surveilled this turn, this creature has deathtouch.",
        );
        assert!(
            agent.contains("DidThisTurn(Performs { who: You, action: \"surveil\" })"),
            "{agent}"
        );
        // Near miss: with no "this turn" it is no past action of the
        // turn.
        let ever = trees(
            "Creature — Human Rogue",
            "As long as you've surveilled, this creature has deathtouch.",
        );
        assert!(!ever.contains("action: \"surveil\""), "{ever}");
    }

    #[test]
    fn also_deals_is_a_damage() {
        // Misthios's Fury ([also-deals]).
        let fury = trees(
            "Instant",
            "Some Card deals 3 damage to target creature. If you control an Equipment, Some Card also deals 2 damage to that creature's controller.",
        );
        assert!(
            fury.contains("then: [Damage { source: Some(Objects { quant: SelfRef"),
            "{fury}"
        );
        // Near miss: a bare "it" before "also" is refused (Goblin Barrage:
        // the spell, not the creature the nearest fit would take).
        let barrage = trees(
            "Instant",
            "Some Card deals 4 damage to target creature. If this spell was kicked, it also deals 4 damage to target player or planeswalker.",
        );
        assert!(barrage.starts_with("[None"), "{barrage}");
    }

    #[test]
    fn attacks_a_player_alone() {
        // Yuriko, Blade of the Mighty ([attacks-alone]).
        let yuriko = trees(
            "Legendary Creature — Human Ninja",
            "Whenever a creature you control attacks a player alone, it gains double strike until end of turn.",
        );
        assert!(
            yuriko.contains("When(AttacksAlone { what: Objects { quant: Introduced(0)")
                && yuriko.contains("at: Some(Player(APlayer)) })"),
            "{yuriko}"
        );
        // Near miss: an attack on a player with no "alone" is no attack
        // alone.
        let any = trees(
            "Legendary Creature — Human Ninja",
            "Whenever a creature you control attacks a player, it gains double strike until end of turn.",
        );
        assert!(
            any.starts_with("[Some(") && !any.contains("AttacksAlone"),
            "{any}"
        );
    }

    #[test]
    fn each_of_your_opponents_is_each_opponent() {
        // Everything Pizza, Aurelia ([each-of-your-opponents]).
        let pizza = trees("Sorcery", "Each of your opponents discards a card.");
        assert!(pizza.contains("Discard { who: EachOpponent"), "{pizza}");
        // Near miss: "each of your" before another noun names no player.
        let team = trees("Sorcery", "Each of your teammates discards a card.");
        assert!(!team.contains("EachOpponent"), "{team}");
    }

    #[test]
    fn this_spell_cant_be_copied() {
        // Choreographed Sparks ([cant-be-copied]).
        let sparks = trees("Instant", "This spell can't be copied.");
        assert!(sparks.contains("rule: CantBeCopied"), "{sparks}");
        // Near miss: a copy restricted to some copiers says more than the
        // rule holds.
        let by = trees(
            "Instant",
            "This spell can't be copied by spells your opponents control.",
        );
        assert!(!by.contains("CantBeCopied"), "{by}");
    }

    #[test]
    fn groups_and_groups_are_one_group() {
        // Death Baron ([groups-and-groups]).
        let baron = trees(
            "Creature — Zombie Wizard",
            "Skeletons you control and other Zombies you control get +1/+1 and have deathtouch.",
        );
        assert!(baron.contains("posts: [Controller(You)], or: Some(Filter { alts: [[State(Other), Subtype(\"zombie\")]]"), "{baron}");
        // Near miss: a group and one object are two subjects, not one
        // group.
        let one = trees(
            "Enchantment",
            "Goblins you control and enchanted creature have menace.",
        );
        assert!(!one.contains("or: Some("), "{one}");
    }

    #[test]
    fn players_cant_draw_cards() {
        // Omen Machine, Mornsong Aria ([cant-draw-cards]).
        let aria = trees("Enchantment", "Players can't draw cards or gain life.");
        assert!(
            aria.contains("rules: [CantDrawCards, CantGainLife]"),
            "{aria}"
        );
        // Near miss: "draw extra cards" is not every draw.
        let extra = trees("Enchantment", "Players can't draw extra cards.");
        assert!(!extra.contains("CantDrawCards"), "{extra}");
    }

    #[test]
    fn for_each_different_mana_value() {
        // Lunar Insight ([different-values-among]).
        let lunar = trees(
            "Sorcery",
            "Draw a card for each different mana value among nonland permanents you control.",
        );
        assert!(
            lunar.contains("Repeat { times: DifferentValuesAmong { stat: ManaValue"),
            "{lunar}"
        );
        // b122: power and toughness are read the same way (Golden Ratio).
        let power = trees(
            "Sorcery",
            "Draw a card for each different power among creatures you control.",
        );
        assert!(
            power.contains("Repeat { times: DifferentValuesAmong { stat: Power"),
            "{power}"
        );
        // Near miss: a "different" that is no stat is not read here.
        let color = trees(
            "Sorcery",
            "Draw a card for each different color among creatures you control.",
        );
        assert!(!color.contains("DifferentValuesAmong"), "{color}");
    }

    #[test]
    fn is_the_chosen_color() {
        // Alloy Golem ([is-chosen-color]).
        let golem = trees(
            "Artifact Creature — Golem",
            "This creature is the chosen color.",
        );
        assert!(golem.contains("types: ChosenColor"), "{golem}");
        // Near miss: a color added to the others is not the replacing
        // rule.
        let added = trees(
            "Artifact Creature — Golem",
            "This creature is the chosen color in addition to its other colors.",
        );
        assert!(!added.contains("ChosenColor"), "{added}");
    }
}

#[cfg(test)]
mod round_b122 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn a_supertype_alone_is_added() {
        // Rootpath Purifier, In Bolas's Clutches ([supertype-is-added]).
        let basic = trees(
            "Creature — Elemental",
            "Lands you control and land cards in your library are basic.",
        );
        assert!(
            basic.contains("Static([AlsoIs {") && basic.contains("Supertype(\"basic\")"),
            "{basic}"
        );
        let legendary = trees("Enchantment — Aura", "Enchanted permanent is legendary.");
        assert!(legendary.contains("Static([AlsoIs {"), "{legendary}");
        // Near miss: a card type beside the supertype is set, and replaces.
        let artifact = trees(
            "Enchantment — Aura",
            "Enchanted permanent is a legendary artifact.",
        );
        assert!(
            artifact.contains("Static([Is {")
                && artifact.contains("Supertype(\"legendary\"), Type(\"artifact\")"),
            "{artifact}"
        );
    }

    #[test]
    fn targets_controlled_by_different_players() {
        // Run Away Together ([different-controllers]).
        let run = trees(
            "Instant",
            "Choose two target creatures controlled by different players. Return those creatures to their owners' hands.",
        );
        assert!(run.contains("posts: [DifferentControllers]"), "{run}");
        // Near miss: "different opponents" is not this restriction.
        let opp = trees(
            "Instant",
            "Choose two target creatures controlled by different opponents. Return those creatures to their owners' hands.",
        );
        assert!(!opp.contains("DifferentControllers"), "{opp}");
    }

    #[test]
    fn you_lose_control_of() {
        // Khârn the Betrayer, Ray of Command ([loses-control]).
        let kharn = trees(
            "Legendary Creature — Human Warrior",
            "When you lose control of this creature, draw two cards.",
        );
        assert!(
            kharn.contains("When(LosesControl { who: You, what: Objects { quant: SelfRef"),
            "{kharn}"
        );
        let ray = trees(
            "Instant",
            "Untap target creature an opponent controls and gain control of it until end of turn. That creature gains haste until end of turn. When you lose control of the creature, tap it.",
        );
        assert!(
            ray.contains(
                "DelayedWhen { event: LosesControl { who: You, what: Objects { quant: Bound(0)"
            ),
            "{ray}"
        );
        // Near miss: "lose" without "control of" is another event.
        let life = trees("Creature — Horror", "Whenever you lose life, draw a card.");
        assert!(
            life.contains("LosesLife") && !life.contains("LosesControl"),
            "{life}"
        );
    }

    #[test]
    fn their_owners_graveyard() {
        // Duplicity, Knowledge Vault ([owners-zone-their]).
        let vault = trees(
            "Artifact",
            "When this artifact leaves the battlefield, put all cards exiled with it into their owner's graveyard.",
        );
        assert!(vault.contains("to: OwnersGraveyard"), "{vault}");
    }

    #[test]
    fn counters_on_a_group() {
        // Toph, the Blind Bandit ([counters-on-group]).
        let toph = trees(
            "Legendary Creature — Human Warrior Ally",
            "This creature's power is equal to the number of +1/+1 counters on lands you control.",
        );
        assert!(
            toph.contains("posts: [On(Objects { quant: Plural"),
            "{toph}"
        );
        // Near miss: one object that is no pronoun is not this arm's.
        let one = trees(
            "Creature — Elemental",
            "This creature's power is equal to the number of +1/+1 counters on target creature.",
        );
        assert!(!one.contains("On(Objects { quant: Target"), "{one}");
    }

    #[test]
    fn becomes_all_colors() {
        // Scrapbasket ([all-colors]).
        let scrap = trees(
            "Artifact Creature — Scarecrow",
            "{1}: This creature becomes all colors until end of turn.",
        );
        assert!(
            scrap.contains(
                "types: [Color(White), Color(Blue), Color(Black), Color(Red), Color(Green)]"
            ),
            "{scrap}"
        );
    }

    #[test]
    fn each_combat_this_turn() {
        // Full Throttle ([each-step-this-turn]).
        let full = trees(
            "Sorcery",
            "At the beginning of each combat this turn, untap all creatures that attacked this turn.",
        );
        assert!(
            full.contains("During { dur: ThisTurn, then: [Delayed { step: Combat(EachTurns)"),
            "{full}"
        );
        // Near miss: one named step does not repeat.
        let one = trees(
            "Sorcery",
            "At the beginning of the end step this turn, draw a card.",
        );
        assert!(
            !one.contains("During { dur: ThisTurn, then: [Delayed"),
            "{one}"
        );
    }

    #[test]
    fn you_can_spend_mana_of_any_type() {
        // Vizier of the Menagerie ([any-type-spent]).
        let vizier = trees(
            "Creature — Naga Cleric",
            "You can spend mana of any type to cast creature spells.",
        );
        assert!(vizier.contains("Static([SpendAsAnyType([Cast("), "{vizier}");
    }

    #[test]
    fn named_card_and_a_group() {
        // Yuna, Hope of Spira ([self-and]).
        let yuna = trees(
            "Legendary Enchantment Creature — Human Cleric",
            "During your turn, Some Card and enchantment creatures you control have trample, lifelink, and ward {2}.",
        );
        assert!(
            yuna.contains("quant: SelfAnd(Objects { quant: SelfRef"),
            "{yuna}"
        );
        // Near miss: "or" is not this arm's.
        let or = trees(
            "Creature — Human",
            "Whenever Some Card or a creature you control dies, draw a card.",
        );
        assert!(!or.contains("SelfOrA(Objects { quant: SelfRef"), "{or}");
    }

    #[test]
    fn cards_and_cards() {
        // Tannuk, Steadfast Second ([spells-and-spells]).
        let tannuk = trees(
            "Legendary Creature — Kavu Pilot",
            "Artifact cards and red creature cards in your hand have warp {2}{R}.",
        );
        assert!(
            tannuk.contains(
                "alts: [[Type(\"artifact\")], [Color(Red), Type(\"creature\")]], kind: Some(Card)"
            ),
            "{tannuk}"
        );
        // Near miss: two different nouns are not one set of either.
        let mixed = trees(
            "Legendary Creature — Kavu Pilot",
            "Artifact cards and red creature spells in your hand have warp {2}{R}.",
        );
        assert!(
            !mixed.contains("alts: [[Type(\"artifact\")], [Color(Red), Type(\"creature\")]]"),
            "{mixed}"
        );
    }
}

#[cfg(test)]
mod round_b123 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn a_static_base_size_takes_where_x() {
        // Aettir and Priwen ([where-x-binds]).
        let a = trees(
            "Legendary Artifact — Equipment",
            "Equipped creature has base power and toughness X/X, where X is your life total.",
        );
        assert!(
            a.contains("Static([Where { inner: BasePt { what: Objects { quant: Equipped")
                && a.contains("x: LifeTotal(You)"),
            "{a}"
        );
        // Near miss: a "where" that defines no X is not this arm's; the
        // line does not parse rather than drop the clause.
        let b = trees(
            "Legendary Artifact — Equipment",
            "Equipped creature has base power and toughness X/X, where it is attacking.",
        );
        assert!(b.contains("[None]"), "{b}");
    }

    #[test]
    fn exile_it_from_a_graveyard() {
        // Tinybones, Bauble Burglar; Toluz, Clever Conductor ([exile-it-from]).
        let a = trees(
            "Legendary Creature — Raccoon Rogue",
            "Whenever an opponent discards a card, exile it from their graveyard with a stash counter on it.",
        );
        assert!(a.contains("ExileWithCounters { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [In(Graveyard(That))]"), "{a}");
        let b = trees(
            "Legendary Creature — Human Wizard",
            "Whenever you discard one or more cards, exile them from your graveyard.",
        );
        assert!(b.contains("Exile(Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [In(Graveyard(You))]"), "{b}");
        // Near miss: "from" another zone is not where the card is said to
        // be by this arm.
        let c = trees(
            "Creature",
            "Whenever you discard one or more cards, exile them from your hand.",
        );
        assert!(!c.contains("In(Hand(You))"), "{c}");
    }

    #[test]
    fn the_same_amount_of_one_mana_or_another() {
        // Brigid, Clachan's Heart ([mana-amount-or]).
        let a = trees(
            "Creature",
            "{T}: Add X {G} or X {W}, where X is the number of other creatures you control.",
        );
        assert!(a.contains("AddMana(Or([AmountOf { mana: Mana([\"G\"]), n: X }, AmountOf { mana: Mana([\"W\"]), n: X }]))"), "{a}");
        // Near miss: two different amounts are not this arm's.
        let b = trees(
            "Creature",
            "{T}: Add X {G} or two {W}, where X is the number of other creatures you control.",
        );
        assert!(!b.contains("Or([AmountOf"), "{b}");
    }

    #[test]
    fn an_even_or_odd_number_of_counters() {
        // Sab-Sunen, Luxa Embodied ([amount-parity]).
        let a = trees(
            "Legendary Creature — Avatar",
            "This creature can't attack or block unless it has an even number of counters on it.",
        );
        assert!(a.contains("AmountParity { n: CountOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Counter(None)), posts: [On(Objects { quant: SelfRef"), "{a}");
        assert!(a.contains("parity: Even"), "{a}");
        let b = trees("Legendary Creature — Avatar", "At the beginning of your first main phase, put a +1/+1 counter on this creature. Then if it has an odd number of counters on it, draw two cards.");
        assert!(b.contains("parity: Odd"), "{b}");
        // Near miss: counters of one kind are not this arm's, which reads
        // every counter together.
        let c = trees("Legendary Creature — Avatar", "This creature can't attack or block unless it has an even number of +1/+1 counters on it.");
        assert!(!c.contains("Counter(None)"), "{c}");
    }

    #[test]
    fn lands_gain_all_basic_land_types() {
        // Energybending ([all-creature-types]).
        let a = trees(
            "Instant — Lesson",
            "Lands you control gain all basic land types until end of turn.",
        );
        assert!(a.contains("AlsoIs { what: Objects { quant: Plural, filter: Filter { alts: [[Type(\"land\")]], kind: None, posts: [Controller(You)], or: None } }, types: EveryBasicLandType, dur: UntilEndOfTurn }"), "{a}");
        // Near miss: "all land types" is not the basic ones.
        let b = trees(
            "Instant",
            "Lands you control gain all land types until end of turn.",
        );
        assert!(!b.contains("EveryBasicLandType"), "{b}");
    }

    #[test]
    fn gains_a_keyword_and_becomes_a_color() {
        // Miles Morales, Disciple of Kangee ([gains-and-becomes]).
        let a = trees(
            "Creature",
            "{U}, {T}: Target creature gains flying and becomes blue until end of turn.",
        );
        assert!(a.contains("types: [Color(Blue)], gains: [Keyword { name: \"flying\", param: None }], keeps: OtherTypes, dur: UntilEndOfTurn"), "{a}");
        // Near miss: a creature type after "and becomes" is not this arm's.
        let b = trees(
            "Creature",
            "{U}, {T}: Target creature gains flying and becomes a Spirit until end of turn.",
        );
        assert!(!b.contains("Subtype(\"spirit\")], gains: [Keyword"), "{b}");
    }
}

#[cfg(test)]
mod round_b124 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn the_cards_exiled_with_it_are_every_card_its_link_exiled() {
        // Toluz, Clever Conductor ([exiled-with-it]).
        let a = trees(
            "Legendary Creature — Human Wizard",
            "Whenever you discard one or more cards, exile them from your graveyard.\nWhen this creature dies, put the cards exiled with it into their owner's hand.",
        );
        assert!(a.contains("Move { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(Objects { quant: SelfRef"), "{a}");
        assert!(!a.contains("LinkedBound"), "{a}");
        // Near miss: one card exiled with it is still a reference to the
        // card its link exiled. (Its link happens once for this object:
        // a trigger's would be every card, by the b125 return rule.)
        let b = trees(
            "Legendary Creature — Human Wizard",
            "As this creature enters, you may exile a card from your graveyard.\nWhen this creature dies, put the card exiled with it into its owner's hand.",
        );
        assert!(
            b.contains("Move { what: Objects { quant: LinkedBound"),
            "{b}"
        );
    }

    #[test]
    fn put_there_this_turn_names_the_zone_it_came_from() {
        // Night Nurse, Abyssal Harvester ([put-there-this-turn]).
        let a = trees(
            "Creature — Human",
            "When this creature enters, choose target permanent card in your graveyard that was put there from anywhere this turn. Return it to your hand.",
        );
        assert!(
            a.contains("PutThereThisTurn { from: Some(Anywhere) }"),
            "{a}"
        );
        let b = trees(
            "Creature — Horror",
            "{T}: Exile target creature card from a graveyard that was put there this turn.",
        );
        assert!(b.contains("PutThereThisTurn { from: None }"), "{b}");
        // Near miss: "from" a thing that is no zone is no origin.
        let c = trees(
            "Creature — Horror",
            "{T}: Exile target creature card from a graveyard that was put there from a spell this turn.",
        );
        assert!(!c.contains("PutThereThisTurn"), "{c}");
    }

    #[test]
    fn a_return_of_what_a_trigger_exiled_is_every_card_exiled_with_it() {
        // Oblivion Ring, Ugin's Labyrinth ([exiled-with-it], b125): the
        // exiling trigger can resolve twice, so the return takes them all.
        let a = trees(
            "Enchantment",
            "When this enchantment enters, exile another target nonland permanent.\nWhen this enchantment leaves the battlefield, return the exiled card to the battlefield under its owner's control.",
        );
        assert!(a.contains("Move { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(Objects { quant: SelfRef"), "{a}");
        assert!(
            a.contains("under: Some(OwnerOf(Objects { quant: Itself"),
            "{a}"
        );
        assert!(!a.contains("LinkedBound"), "{a}");
        // Near miss: "as this creature enters" happens once for this
        // object, so its exiled card stays the one it exiled.
        let b = trees(
            "Creature — Beast",
            "As this creature enters, you may exile a creature card from your graveyard.\nWhen this creature leaves the battlefield, return the exiled card to the battlefield under its owner's control.",
        );
        assert!(
            b.contains("Move { what: Objects { quant: LinkedBound"),
            "{b}"
        );
    }

    #[test]
    fn the_exiled_card_of_a_repeatable_link_is_every_card_exiled_with_it() {
        // The Measure of a Man, Territory Forge, Watcher for Tomorrow
        // ([exiled-with-it], b126): a chapter, hideaway, or any use of the
        // exiled card, not only a return.
        let exiled_with = "Objects { quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(Objects { quant: SelfRef";
        let a = trees(
            "Enchantment — Saga",
            "I — Exile target creature an opponent controls.\nII — Draw a card.\nIII — Return the exiled card to the battlefield under its owner's control.",
        );
        assert!(a.contains(exiled_with) && !a.contains("LinkedBound"), "{a}");
        let b = trees(
            "Artifact",
            "When this artifact enters, exile target artifact or land.\nThis artifact has all activated abilities of the exiled card.",
        );
        assert!(b.contains(exiled_with) && !b.contains("LinkedBound"), "{b}");
        let c = trees(
            "Land",
            "Hideaway 4\n{W}, {T}: You may play the exiled card without paying its mana cost.",
        );
        assert!(c.contains(exiled_with) && !c.contains("LinkedBound"), "{c}");
        // Near miss: "as this artifact enters" exiles once, so the static's
        // "exiled card" stays the one it exiled (fails when the linked
        // line's kind is not checked).
        let d = trees(
            "Artifact",
            "As this artifact enters, exile an artifact card from a graveyard.\nThis artifact has all activated abilities of the exiled card.",
        );
        assert!(d.contains("of: Objects { quant: LinkedBound"), "{d}");
        // "the exiled card's owner" is each owner of one (Unidentified
        // Hovership, Skyclave Apparition, Spell Queller; b126), each with
        // their own cards.
        let e = trees(
            "Creature — Illusion",
            "When this creature enters, exile up to one target nonland permanent you don't control.\nWhen this creature leaves the battlefield, the exiled card's owner may cast it without paying its mana cost.",
        );
        assert!(
            e.contains("ForEach { order: Leading, each: Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Player), posts: [WhoOwns(Objects { quant: All")
                && e.contains("May { who: That, then: [Cast")
                && e.contains("Owner(That)")
                && !e.contains("LinkedBound"),
            "{e}"
        );
        // Near miss: "as this creature enters" exiles once, so its owner
        // is the one card's (fails when the linked line's kind is not
        // checked in the owner loop).
        let g = trees(
            "Creature — Illusion",
            "As this creature enters, you may exile a creature card from a graveyard.\nWhen this creature leaves the battlefield, the exiled card's owner manifests dread.",
        );
        assert!(
            g.contains("OwnerOf(Objects { quant: LinkedBound") && !g.contains("WhoOwns"),
            "{g}"
        );
        // "it" of the exiled card in the same line (Summoner's Egg, b127)
        // is the same cards; "If it's a creature card, put it onto the
        // battlefield" puts each one that is a creature card (b128, the
        // Egg's ruling: "If the card is not a creature card when it's
        // turned face up, it remains exiled face up").
        let f = trees(
            "Artifact Creature — Construct",
            "When this creature enters, you may exile a card from your hand face down.\nWhen this creature dies, turn the exiled card face up. If it's a creature card, put it onto the battlefield under your control.",
        );
        assert!(
            f.contains(&format!("TurnFaceUp({exiled_with}"))
                && f.contains("Move { what: Objects { quant: All, filter: Filter { alts: [[Type(\"creature\")]], kind: Some(Card), posts: [ExiledWith(")
                && !f.contains("If {")
                && !f.contains("LinkedBound"),
            "{f}"
        );
        // Near miss: an "it" into a repeatable line on a line that never
        // says "the exiled card" is what that line made or returned
        // (Diabolic Servitude), and stays bound to it (fails when any
        // reference into a repeatable line is rewritten).
        let h = trees(
            "Enchantment",
            "When this enchantment enters, return target creature card from your graveyard to the battlefield.\nWhen the creature put onto the battlefield with this enchantment dies, exile it.",
        );
        assert!(
            h.contains("LinkedBound") && !h.contains("ExiledWith"),
            "{h}"
        );
        // "where X is the mana value of the exiled card" after "the exiled
        // card's owner" is every card exiled with it, not that owner's:
        // Skyclave Apparition's ruling, "each of those players creates a
        // token with power and toughness equal to the sum of the mana
        // values of all cards exiled by the first ability" (b127).
        let k = trees(
            "Creature — Illusion",
            "When this creature enters, exile up to one target nonland, nontoken permanent you don't control with mana value 4 or less.\nWhen this creature leaves the battlefield, the exiled card's owner creates an X/X blue Illusion creature token, where X is the mana value of the exiled card.",
        );
        assert!(
            k.contains("WhoOwns(")
                && k.contains(&format!("x: ManaValueOf({exiled_with}"))
                && !k.contains("Owner(That)"),
            "{k}"
        );
    }

    #[test]
    fn the_exiled_cards_left_after_a_choice_go_whatever_was_chosen() {
        // The Creation of Avacyn III (b128): "Regardless of what you
        // choose, any remaining exiled cards will be put into their owners'
        // hands", so the hand move is unconditional, and the choice stays
        // all or none once at least one is a creature card.
        let a = trees(
            "Enchantment — Saga",
            "I — Search your library for a card, exile it face down, then shuffle.\nII — Draw a card.\nIII — You may put the exiled card onto the battlefield if it's a creature card. If you don't put it onto the battlefield, put it into its owner's hand.",
        );
        assert!(
            a.contains("cond: Is { what: Objects { quant: AtLeast(N(1))")
                && a.contains("then: [May { who: You, then: [Move { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(")
                && !a.contains("ThisWay")
                && a.contains("to: OwnersHand"),
            "{a}"
        );
        // Near miss: when what was put is not the exiled cards, the hand
        // move still waits on it (fails when the Puts' object is not
        // checked).
        let b = trees(
            "Enchantment — Saga",
            "I — Search your library for a card, exile it face down, then shuffle.\nII — Draw a card.\nIII — You may put a creature card from your hand onto the battlefield. If you don't put it onto the battlefield, put the exiled card into its owner's hand.",
        );
        assert!(b.contains("Not(ThisWay(Puts"), "{b}");
    }

    #[test]
    fn an_exiled_card_whose_exiling_line_did_not_parse_is_every_card_exiled_with_it() {
        // Wormfang Drake, Savior of Ollenbock (b127): the exiling line does
        // not parse, so the resolver left "the exiled card" unbound, and
        // "its owner" read as this card's. It is every card exiled with it
        // (CR 607.2a), each under its own owner's control.
        let a = trees(
            "Creature — Nightmare Insect",
            "When this creature enters, sacrifice it unless you exile a creature you control other than this creature.\nWhen this creature leaves the battlefield, return the exiled card to the battlefield under its owner's control.",
        );
        assert!(
            a.contains("Move { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Card), posts: [ExiledWith(")
                && a.contains("under: Some(OwnerOf(Objects { quant: Itself")
                && !a.contains("Unresolved"),
            "{a}"
        );
        // Near miss: "its owner" when the line returns this card stays
        // this card's owner (fails when the owner is rewritten for any
        // Move).
        let b = trees(
            "Creature — Nightmare Insect",
            "When this creature dies, return it to the battlefield under its owner's control.",
        );
        assert!(
            b.contains("under: Some(OwnerOf(Objects { quant: SelfRef")
                && !b.contains("quant: Itself"),
            "{b}"
        );
    }

    #[test]
    fn an_aura_is_attached_to_a_player() {
        // Archnemesis ([attach-to-player], b127).
        let a = trees(
            "Enchantment — Aura Curse",
            "Whenever a player attacks you, you may attach this Aura to that player.",
        );
        assert!(
            a.contains("Attach { what: Objects { quant: SelfRef") && a.contains("to: Player(That)"),
            "{a}"
        );
        // Curse of Leeches: "a player", chosen as it transforms.
        let b = trees(
            "Enchantment — Aura Curse",
            "As this permanent transforms into this card, attach it to a player.",
        );
        assert!(b.contains("to: Player(APlayer)"), "{b}");
        // An object is still objects.
        let c = trees(
            "Artifact — Equipment",
            "Whenever a player attacks you, attach this Equipment to target creature that player controls.",
        );
        assert!(
            c.contains("to: Objects(") && !c.contains("to: Player("),
            "{c}"
        );
    }

    #[test]
    fn exile_one_face_down_after_a_look_is_one_of_them() {
        // Clone Shell ([one-of-them], b127).
        let a = trees(
            "Artifact Creature — Shapeshifter",
            "Imprint — When this creature enters, look at the top four cards of your library, exile one face down, then put the rest on the bottom of your library in any order.",
        );
        assert!(
            a.contains("quant: N(N(1)), filter: Filter { alts: [], kind: None, posts: [FromAmong(")
                && a.contains("ExileFaceDown("),
            "{a}"
        );
        // Near miss: a sentence of its own (Vivien, Champion of the Wilds)
        // is refused, whose later "it" the resolver binds to the rest
        // (fails when the comma before the verb is not checked).
        let b = trees(
            "Legendary Planeswalker — Vivien",
            "−2: Look at the top three cards of your library. Exile one face down and put the rest on the bottom of your library in any order.",
        );
        assert!(!b.contains("ExileFaceDown("), "{b}");
    }

    #[test]
    fn all_other_tokens_after_a_creation_are_other_than_the_new_token() {
        // Abyssal Harvester ([other-than-named-before], b126).
        let a = trees(
            "Creature — Nightmare Warlock",
            "{T}: Exile target creature card from a graveyard. Create a token that's a copy of it, except it's a Nightmare in addition to its other types. Then exile all other Nightmare tokens you control.",
        );
        assert!(
            a.contains("With { bind: [Objects { quant: Made")
                && a.contains("alts: [[OtherThan(Objects { quant: Bound(0)")
                && !a.contains("State(Other)"),
            "{a}"
        );
        // Near miss: "all other creatures" after a creation is other than
        // the permanent (fails when the token kind is not checked).
        let b = trees(
            "Creature — Nightmare Warlock",
            "{T}: Create a 1/1 black Nightmare creature token. Then exile all other creatures you control.",
        );
        assert!(
            b.contains("State(Other)") && !b.contains("OtherThan("),
            "{b}"
        );
    }

    #[test]
    fn the_damage_cant_be_prevented_is_the_damage_before() {
        // Combust, Arrow Storm ([damage-cant-be-prevented]).
        let a = trees(
            "Instant",
            "This spell deals 5 damage to target creature. The damage can't be prevented.",
        );
        assert!(
            a.contains("unpreventable: true, excess_to: None }])"),
            "{a}"
        );
        let b = trees(
            "Sorcery",
            "This spell deals 4 damage to any target.\nIf you attacked this turn, instead this spell deals 5 damage to that permanent or player and the damage can't be prevented.",
        );
        assert!(
            b.contains("Instead { cond: YouAttackedThisTurn, then: [Damage {")
                && b.contains("unpreventable: true, excess_to: None }] }"),
            "{b}"
        );
        // Near miss: with no damage before it, the sentence is no lasting
        // rule; the line is refused.
        let c = trees(
            "Instant",
            "Destroy target creature. The damage can't be prevented.",
        );
        assert!(c.contains("[None]"), "{c}");
    }

    #[test]
    fn counters_among_a_group_are_the_counters_on_it() {
        // Maester Seymour, Tom Bombadil ([counters-on-group]).
        let a = trees(
            "Legendary Creature — Human",
            "As long as there are four or more lore counters among Sagas you control, this creature has hexproof.",
        );
        assert!(a.contains("kind: Some(Counter(Some(\"lore\"))), posts: [On(Objects { quant: Plural, filter: Filter { alts: [[Subtype(\"saga\")]]"), "{a}");
        // Near miss: "among" one object at a time is no group.
        let b = trees(
            "Creature",
            "This creature gets +1/+1 for each counter among each creature you control.",
        );
        assert!(!b.contains("On(Objects { quant: Each"), "{b}");
    }

    #[test]
    fn the_first_time_during_each_of_your_turns() {
        // Cat Collector, Valgavoth ([first-time-during-each]).
        let a = trees(
            "Creature — Cat",
            "Whenever you gain life for the first time during each of your turns, create a 1/1 white Cat creature token.",
        );
        assert!(
            a.contains("When(While { event: FirstTimeEachTurn(GainsLife"),
            "{a}"
        );
        assert!(a.contains("cond: ItsYourTurn })"), "{a}");
        // Near miss: no other span than "your turns" or "their turns".
        let b = trees(
            "Creature — Cat",
            "Whenever you gain life for the first time during each of your upkeeps, create a 1/1 white Cat creature token.",
        );
        assert!(!b.contains("FirstTimeEachTurn"), "{b}");
    }
}

#[cfg(test)]
mod round_b126 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn a_token_named_after_this_card_keeps_its_name() {
        // Koma, Cosmos Serpent ([token-named-after-self]).
        let a = trees(
            "Legendary Creature — Serpent",
            "At the beginning of each upkeep, create a 3/3 blue Serpent creature token named Some Card's Coil.",
        );
        assert!(
            a.contains("CreateNamed {") && a.contains("name: \"Some Card's Coil\""),
            "{a}"
        );
        // Near miss: "named ~" with no possessive is this card's name, and
        // no token name is built from it.
        let b = trees(
            "Legendary Creature — Serpent",
            "At the beginning of each upkeep, create a 3/3 blue Serpent creature token named Some Card.",
        );
        assert!(!b.contains("name: \"~\""), "{b}");
    }

    #[test]
    fn a_name_keeps_its_printed_case() {
        // Heartstring Puller, Hanweir Battlements ([printed-name-case]).
        let a = trees(
            "Creature — Wizard",
            "When this creature enters, create a 2/2 colorless Wizard Soldier creature token named Cadet.",
        );
        assert!(a.contains("name: \"Cadet\""), "{a}");
        let b = trees(
            "Sorcery",
            "Search your library for a card named Hanweir Garrison, reveal it, put it into your hand, then shuffle.",
        );
        assert!(b.contains("NamedCard(\"Hanweir Garrison\")"), "{b}");
        // Near miss: the name's word printed lower case earlier in the line
        // is the counter's, not the token's name.
        let c = trees(
            "Creature — Serpent",
            "When this creature enters, put a coil counter on it, then create a 1/1 blue Serpent creature token named Coil.",
        );
        assert!(c.contains("name: \"Coil\""), "{c}");
    }

    #[test]
    fn next_time_damage_is_dealt_instead() {
        // Beacon of Destiny ([next-time-redirect]).
        let a = trees(
            "Creature — Human Cleric",
            "{T}: The next time a source of your choice would deal damage to you this turn, that damage is dealt to this creature instead.",
        );
        assert!(
            a.contains("NextTime { event: DealsDamageTo {")
                && a.contains("then: [RedirectDamage([Objects(Objects { quant: SelfRef"),
            "{a}"
        );
        // Near miss: no replaced event says which damage.
        let b = trees(
            "Instant",
            "If you control a Knight, that damage is dealt to you instead.",
        );
        assert!(b == "[None]", "{b}");
    }

    #[test]
    fn the_creature_it_haunts() {
        // Orzhov Euthanist, Seize the Soul ([haunted]).
        let a = trees(
            "Creature — Human Assassin",
            "When this creature enters or the creature it haunts dies, destroy target creature that was dealt damage this turn.",
        );
        assert!(
            a.contains("Dies(Objects { quant: Haunted, filter: Filter { alts: [], kind: None"),
            "{a}"
        );
        let b = trees(
            "Sorcery",
            "When the creature this card haunts dies, target player discards a card.",
        );
        assert!(b.contains("When(Dies(Objects { quant: Haunted"), "{b}");
        // Near miss: the creature that haunts it is another object, not the
        // one its haunt ability targeted.
        let c = trees(
            "Creature — Spirit",
            "When the creature that haunts it dies, draw a card.",
        );
        assert!(!c.contains("Haunted"), "{c}");
    }

    #[test]
    fn for_each_kind_of_counter() {
        // Powerful Broker ([for-each-counter-kind]).
        let a = trees(
            "Creature — Human",
            "{T}: For each kind of counter on target permanent or player, give that permanent or player another counter of that kind. Activate only as a sorcery.",
        );
        assert!(
            a.contains("ForEachCounterKind { on: Objects { quant: Introduced(0)")
                && a.contains(
                    "then: [PutCounters { n: N(1), kind: Chosen, on: Objects { quant: Bound(0)"
                ),
            "{a}"
        );
        // Near miss: "of that kind" with no kind said before it.
        let b = trees(
            "Creature — Human",
            "Whenever you attack, give target creature another counter of that kind.",
        );
        assert!(b == "[None]", "{b}");
    }

    #[test]
    fn pay_to_end_this_effect() {
        // Tempting Licid ([pay-to-end-effect]).
        let a = trees(
            "Creature — Licid",
            "{G}, {T}: This creature loses this ability and becomes an Aura enchantment with enchant creature. Attach it to target creature. You may pay {G} to end this effect.",
        );
        assert!(
            a.contains("LoseThisAbility { what: Objects { quant: SelfRef")
                && a.matches("dur: UntilPaidToEnd { who: You, cost: [Mana(Mana([\"G\"]))] }")
                    .count()
                    == 2
                && a.contains("Attach {"),
            "{a}"
        );
        // Near miss: nothing before the sentence lasts, so it ends nothing.
        let b = trees(
            "Creature — Licid",
            "{G}, {T}: Draw a card. You may pay {G} to end this effect.",
        );
        assert!(b == "[None]", "{b}");
    }

    #[test]
    fn otherwise_after_a_conditional_static() {
        // Gift of Fangs ([static-otherwise]): the second rule holds while
        // the first's condition doesn't.
        let a = trees(
            "Enchantment — Aura",
            "Enchanted creature gets +2/+2 as long as it's a Vampire. Otherwise, it gets -2/-2.",
        );
        assert!(
            a.contains("AsLongAs { order: Trailing, cond: Is {")
                && a.contains("AsLongAs { order: Leading, cond: Not(Is {")
                && a.contains("power: N(-2), toughness: N(-2)"),
            "{a}"
        );
        // Near misses: after a leading condition (Mishra's Domination), and
        // an "Otherwise" sentence that never says "it" (Armament of Nyx).
        let b = trees(
            "Enchantment — Aura",
            "As long as you control enchanted creature, it gets +2/+2. Otherwise, it can't block.",
        );
        assert!(!b.contains("Not(YouControl"), "{b}");
        let c = trees(
            "Enchantment — Aura",
            "Enchanted creature has double strike as long as it's an enchantment. Otherwise, prevent all damage that would be dealt by enchanted creature.",
        );
        assert!(!c.contains("Not(Is"), "{c}");
    }

    #[test]
    fn dealt_excess_damage_is_an_event() {
        // Magmatic Galleon, Rhino's Rampage ([dealt-excess-damage]).
        let a = trees(
            "Artifact — Vehicle",
            "Whenever one or more creatures your opponents control are dealt excess noncombat damage, create a Treasure token.",
        );
        assert!(
            a.contains("When(IsDealtExcessDamage {") && a.contains("damage: Noncombat"),
            "{a}"
        );
        let b = trees(
            "Instant",
            "Target creature you control gets +1/+0 until end of turn. It fights target creature an opponent controls. When excess damage is dealt to the creature an opponent controls this way, destroy up to one target noncreature artifact with mana value 3 or less.",
        );
        assert!(
            b.contains(
                "WhenThisWay { event: IsDealtExcessDamage { what: Objects { quant: Bound(0)"
            ),
            "{b}"
        );
        // Near miss: a player is never dealt excess damage (CR 120.10).
        let c = trees(
            "Creature — Human",
            "Whenever an opponent is dealt excess damage, draw a card.",
        );
        assert!(!c.contains("IsDealtExcessDamage"), "{c}");
    }

    #[test]
    fn each_player_reveals_their_own_card() {
        // Duskmantle Seer ([each-player-reveals]): each player's own
        // revealed card, bound inside that player's pass.
        let a = trees(
            "Creature — Vampire Shaman",
            "At the beginning of your upkeep, each player reveals the top card of their library, loses life equal to that card's mana value, then puts it into their hand.",
        );
        assert!(
            a.contains("ForEach { order: Leading, each: Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Player)")
                && a.contains("then: [With { bind: [Objects { quant: Made")
                && a.contains("RevealTop { who: That, whose: That")
                && a.contains("LoseLife { who: That"),
            "{a}"
        );
        // Near miss: a clause after the reveal with another subject is no
        // clause of each player's pass, so the revealed cards stay one pile.
        let b = trees(
            "Creature — Merfolk Wizard",
            "{U}, {T}: Each player reveals the top card of their library. You may put the revealed cards into their owners' graveyards.",
        );
        assert!(
            b.contains("RevealTop { who: Each") && !b.contains("ForEach"),
            "{b}"
        );
    }

    #[test]
    fn a_permission_to_play_cards_exiled_with_this_is_from_exile() {
        // Nightveil Specter, Rogue Class ([play-exiled-with]).
        let linked = "posts: [ExiledWith(Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } })], or: None } }, zone: Exile }";
        let a = trees(
            "Creature — Specter",
            "You may play lands and cast spells from among cards exiled with this creature.",
        );
        assert!(
            a.contains("PlayFrom { verb: Play, what: Objects { quant: Plural, filter: Filter { alts: [[Type(\"land\")]], kind: None, ")
                && a.contains("PlayFrom { verb: Cast")
                && a.matches(linked).count() == 2,
            "{a}"
        );
        let b = trees(
            "Enchantment — Class",
            "You may play cards exiled with this enchantment.",
        );
        assert!(b.matches(linked).count() == 1, "{b}");
        // Near miss: "from among cards in your graveyard" is no exile
        // permission (fails when the shared set is not checked).
        let c = trees(
            "Creature — Specter",
            "You may play lands and cast spells from among cards in your graveyard.",
        );
        assert!(!c.contains("zone: Exile"), "{c}");
    }

    #[test]
    fn its_activated_abilities_unless_mana_keep_mana_abilities() {
        // Faith's Fetters ([non-mana-abilities-cant]).
        let a = trees(
            "Enchantment — Aura",
            "Enchant permanent\nEnchanted permanent can't attack or block, and its activated abilities can't be activated unless they're mana abilities.",
        );
        assert!(a.contains("rule: NoNonManaActivatedAbilities"), "{a}");
        // Near miss: another "unless" is no mana-ability exception.
        let b = trees(
            "Enchantment — Aura",
            "Enchant permanent\nEnchanted permanent can't attack or block, and its activated abilities can't be activated unless you pay {1}.",
        );
        assert!(!b.contains("NoNonManaActivatedAbilities"), "{b}");
    }
}

#[cfg(test)]
mod round_b128 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn the_cards_revealed_that_werent_put_onto_the_battlefield_are_the_rest() {
        // Genesis Wave ([not-marked-this-way], b128): "that weren't put onto
        // the battlefield" is the "you may put" before, "this way" left out.
        let a = trees(
            "Sorcery",
            "Reveal the top X cards of your library. You may put any number of permanent cards with mana value X or less from among them onto the battlefield. Then put all cards revealed this way that weren't put onto the battlefield into your graveyard.",
        );
        assert!(
            a.contains("posts: [Marked(Revealed), Not(Marked(PutOntoBattlefield))]"),
            "{a}"
        );
        // Near miss: "that weren't put onto the battlefield" going on with
        // where from is no mark of the effect before (fails when what
        // follows is not checked).
        let b = trees(
            "Sorcery",
            "Return all creature cards that weren't put onto the battlefield from your graveyard to your hand.",
        );
        assert!(!b.contains("PutOntoBattlefield"), "{b}");
    }

    #[test]
    fn a_card_put_into_your_hand_or_graveyard_goes_to_one_of_them() {
        // Dina's Guidance ([hand-or-graveyard], b128): one zone or the other.
        let a = trees(
            "Instant",
            "Search your library for a creature card, reveal it, put it into your hand or graveyard, then shuffle.",
        );
        assert!(
            a.contains("Or([Move { what: Objects { quant: Bound(0)")
                && a.contains("to: Hand(You)")
                && a.contains("to: Graveyard(You)"),
            "{a}"
        );
        // Near miss: "or graveyard" after another zone names no zone of
        // the same owner (fails when the first zone is not checked).
        let b = trees(
            "Instant",
            "Search your library for a creature card, reveal it, put it on the bottom of your library or graveyard, then shuffle.",
        );
        assert!(!b.contains("Graveyard(You)"), "{b}");
    }

    #[test]
    fn you_doing_a_keyword_action_is_the_action() {
        // The Queen of Dale ([you-scry], b128): "you recruit" is "recruit".
        let a = trees(
            "Legendary Creature — Human Noble",
            "Whenever an opponent casts their first noncreature spell each turn, you recruit.",
        );
        assert!(
            a.contains("Action { by: None, name: \"recruit\", n: None }"),
            "{a}"
        );
        // "you surveil 1" is the surveil node, not a second encoding.
        let b = trees(
            "Enchantment",
            "When this enchantment enters, you surveil 1.",
        );
        assert!(
            b.contains("Surveil(N(1))") && !b.contains("name: \"surveil\""),
            "{b}"
        );
        // Near miss: "you" takes the verb's plain form only (fails when the
        // form is not checked).
        let c = trees(
            "Legendary Creature — Human Noble",
            "Whenever an opponent casts their first noncreature spell each turn, you recruits.",
        );
        assert!(!c.contains("recruit"), "{c}");
    }

    #[test]
    fn each_player_who_doesnt_is_who_left_the_may_undone() {
        // The Death of Gwen Stacy ([who-doesnt], b128).
        let a = trees(
            "Enchantment — Saga",
            "I — Draw a card.\nII — Each player may discard a card. Each player who doesn't loses 3 life.\nIII — Draw a card.",
        );
        assert!(
            a.contains("LoseLife { who: Who { who: Each, posts: [WhoDoesnt] }, n: N(3) }"),
            "{a}"
        );
        // Near miss: "who doesn't control an Elf" is a condition, not the
        // "may" left undone.
        let b = trees(
            "Creature — Elf Archer",
            "Whenever this creature attacks, each opponent may draw a card. Each opponent who doesn't control an Elf loses 1 life.",
        );
        assert!(!b.contains("WhoDoesnt"), "{b}");
    }

    #[test]
    fn a_card_returned_with_two_kinds_of_counter_enters_with_both() {
        // Perennation ([enters-with-two-kinds], b128).
        let a = trees(
            "Sorcery",
            "Return target permanent card from your graveyard to the battlefield with a hexproof counter and an indestructible counter on it.",
        );
        assert!(
            a.contains("EntersWith { effect: EntersWith { effect: Move {")
                && a.contains("kind: \"hexproof\" }, n: N(1), kind: \"indestructible\" }"),
            "{a}"
        );
        // Near miss: a second count that is no number is refused (fails
        // when the second amount is not checked).
        let b = trees(
            "Sorcery",
            "Return target permanent card from your graveyard to the battlefield with a hexproof counter and X shield counters on it.",
        );
        assert!(!b.contains("\"shield\""), "{b}");
    }
}

#[cfg(test)]
mod round_b129 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn each_of_up_to_two_other_targets_excludes_the_first_target() {
        // Drakuseth ([any-other-target], b129): its ruling, "You can't choose
        // the same target multiple times".
        let a = trees(
            "Legendary Creature — Dragon",
            "Whenever this creature attacks, it deals 4 damage to any target and 3 damage to each of up to two other targets.",
        );
        assert!(
            a.contains("AnyOtherTarget { n: N(2), up_to: true, than: EarlierTargets }"),
            "{a}"
        );
        // Near miss: "other target creatures" is the creature reading, not
        // "other targets" of any kind.
        let b = trees(
            "Legendary Creature — Dragon",
            "Whenever this creature attacks, it deals 4 damage to any target and 3 damage to each of up to two other target creatures.",
        );
        assert!(b.contains("OtherTarget { n: N(2), up_to: true"), "{b}");
        assert!(!b.contains("AnyOtherTarget { n: N(2)"), "{b}");
    }

    #[test]
    fn a_card_put_tapped_and_attacking_that_opponent_attacks_that_opponent() {
        // Kaalia of the Vast ([enters-tapped-and-attacking], b129): "the
        // creature enters attacking that player even if Kaalia is somehow
        // attacking a different player".
        let a = trees(
            "Legendary Creature — Human Cleric",
            "Whenever this creature attacks an opponent, you may put a Dragon creature card from your hand onto the battlefield tapped and attacking that opponent.",
        );
        assert!(a.contains("at: Player(That) }"), "{a}");
        // Shark Shredder: the same, said as a sentence of its own.
        let b = trees(
            "Legendary Creature — Shark Mutant Ninja",
            "Whenever this creature deals combat damage to a player, put up to one target creature card from that player's graveyard onto the battlefield under your control. It enters tapped and attacking that player.",
        );
        assert!(
            b.contains("tapped: true, transformed: false, under: Some(You), order: None }, at: Player(That) }"),
            "{b}"
        );
        // Near miss: a card put into a hand doesn't enter attacking.
        let c = trees(
            "Legendary Creature — Shark Mutant Ninja",
            "Whenever this creature deals combat damage to a player, return up to one target creature card from that player's graveyard to your hand. It enters tapped and attacking that player.",
        );
        assert!(!c.contains("EntersAttacking"), "{c}");
    }

    #[test]
    fn a_flavour_word_may_open_with_a_number() {
        // Jumbo Cactuar ([digit-groups], b129).
        let a = trees(
            "Creature — Cactuar",
            "10,000 Needles — Whenever this creature attacks, it gets +9999/+0 until end of turn.",
        );
        assert!(a.contains("Labelled { label: \"10000 needles\""), "{a}");
        // Near miss: "1 or 2 —" is a die's row, not a label.
        let b = trees(
            "Sorcery",
            "Roll a d4.\n1 or 2 — Draw a card.\n3 or 4 — Draw two cards.",
        );
        assert!(!b.contains("Labelled"), "{b}");
    }

    #[test]
    fn a_static_during_an_end_step_holds_while_it_is_that_step() {
        // Zurgo, Thunder's Decree; Final-Word Phantom ([during-step-static],
        // b129).
        let a = trees(
            "Legendary Creature — Orc Warrior",
            "During your end step, Warrior tokens you control have \"This token can't be sacrificed.\"",
        );
        assert!(a.contains("cond: InStep(EndStep(Yours))"), "{a}");
        let b = trees(
            "Creature — Spirit",
            "During each opponent's end step, you may cast spells as though they had flash.",
        );
        assert!(b.contains("cond: InStep(EndStep(EachOpponent))"), "{b}");
        // Near miss: a step the arm doesn't list is left unread rather than
        // taken for an end step.
        let c = trees(
            "Creature — Spirit",
            "During each opponent's upkeep, you may cast spells as though they had flash.",
        );
        assert!(!c.contains("InStep"), "{c}");
    }

    #[test]
    fn the_players_who_discarded_or_didnt_discard_this_way() {
        // Kroxa, Titan of Death's Hunger; Strongarm Tactics
        // ([who-did-this-way], b133).
        let k = trees(
            "Legendary Creature — Elder Giant",
            "Whenever this creature enters or attacks, each opponent discards a card, then each opponent who didn't discard a nonland card this way loses 3 life.",
        );
        assert!(
            k.contains("LoseLife { who: Who { who: EachOpponent, posts: [Not(DidThisWay(Discards { who: That, what: Objects { quant: One, filter: Filter { alts: [[Non(\"land\")]], kind: Some(Card)"),
            "{k}"
        );
        // Borderland Explorer: the discarded card says which players; the
        // "it" revealed is the land searched for, never that card.
        let b = trees(
            "Creature — Elf Scout",
            "When this creature enters, each player may discard a card. Each player who discarded a card this way may search their library for a basic land card, reveal it, put it into their hand, then shuffle.",
        );
        assert!(
            b.contains("May { who: Who { who: Each, posts: [DidThisWay(Discards {")
                && !b.contains("Discards { who: That, what: Objects { quant: Introduced"),
            "{b}"
        );
        // Near miss: "who sacrificed … this way" is not read (Vaevictis
        // Asmadi's reveal would bind nothing); it fails with a sacrifice arm.
        let s = trees(
            "Sorcery",
            "Each player sacrifices a creature. Each player who sacrificed a creature this way draws two cards.",
        );
        assert!(!s.contains("DidThisWay(Sacrifices"), "{s}");
    }

    #[test]
    fn the_opponents_who_investigated_this_way_did_the_action_the_may_offered() {
        // Wernog, Rider's Chaplain ([who-did-this-way], b129).
        let text = "When this creature enters, each opponent may investigate. You investigate X times, where X is one plus the number of opponents who investigated this way.";
        let a = trees("Legendary Creature — Human Cleric", text);
        assert!(
            a.contains("DidThisWay(Performs { who: That, action: \"investigate\" })"),
            "{a}"
        );
        assert!(a.contains("Repeat { times: X"), "{a}");
        // Near miss: a past verb that is no keyword action is not one.
        let b = trees(
            "Legendary Creature — Human Cleric",
            &text.replace("who investigated", "who attacked"),
        );
        assert!(!b.contains("Performs"), "{b}");
    }
}

#[cfg(test)]
mod round_b134 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn for_each_card_after_a_look_is_each_looked_at_card() {
        // Moonlight Bargain ([each-card-of-those], b134): "For each card"
        // is each of the five cards looked at, not every card in the game.
        let a = trees(
            "Instant",
            "Look at the top five cards of your library. For each card, put that card into your graveyard unless you pay 2 life. Then put the rest into your hand.",
        );
        assert!(
            a.contains("ForEach { order: Leading, each: Objects { quant: Bound(0), filter: Filter { alts: [], kind: Some(Card), posts: [], or: None } }"),
            "{a}"
        );
        // Near miss: a card with a zone names every card there.
        let b = trees(
            "Instant",
            "Look at the top five cards of your library. For each card in your hand, put that card into your graveyard unless you pay 2 life. Then put the rest into your hand.",
        );
        assert!(
            b.contains("ForEach { order: Leading, each: Objects { quant: Plural"),
            "{b}"
        );
    }

    #[test]
    fn what_a_pass_mills_first_is_bound_in_the_pass() {
        // Sivriss, Nightmare Speaker ([made-in-pass], b134): the card
        // milled for this opponent, not every pass's card.
        let a = trees(
            "Legendary Creature — Human Warlock",
            "{T}, Sacrifice another creature or an artifact: For each opponent, you mill a card, then return that card from your graveyard to your hand unless that player pays 3 life.",
        );
        assert!(
            a.contains("then: [With { bind: [Objects { quant: Made, filter: Filter { alts: [], kind: None, posts: [], or: None } }], then: [Mill"),
            "{a}"
        );
        // Near miss: a first effect that makes nothing leaves the binder
        // where it was; the milled card is not the life gained.
        let b = trees(
            "Legendary Creature — Human Warlock",
            "{T}: For each opponent, you gain 1 life, then mill a card, then return that card from your graveyard to your hand unless that player pays 3 life.",
        );
        assert!(!b.contains("then: [With { bind: [Objects { quant: Made, filter: Filter { alts: [], kind: None, posts: [], or: None } }], then: [GainLife"), "{b}");
    }

    #[test]
    fn otherwise_binds_its_found_card_inside_itself() {
        // Dire-Strain Rampage ([branch-binds], b134): the one basic land
        // card is found only when no land was destroyed, so its binder is
        // inside the `Otherwise`, which stays right after its `If`.
        let a = trees(
            "Sorcery",
            "Destroy target artifact, enchantment, or land. If a land was destroyed this way, its controller may search their library for up to two basic land cards, put them onto the battlefield tapped, then shuffle. Otherwise, its controller may search their library for a basic land card, put it onto the battlefield tapped, then shuffle.",
        );
        assert!(a.contains("] }] }] }, Otherwise([May"), "{a}");
        assert!(!a.contains("then: [Otherwise("), "{a}");
    }

    #[test]
    fn those_tokens_plus_a_token_is_an_additional_token() {
        // Quina, Qu Gourmet ([those-tokens-plus], b134).
        let a = trees(
            "Legendary Creature — Qu",
            "If one or more tokens would be created under your control, those tokens plus a 1/1 green Frog creature token are created instead.",
        );
        assert!(a.contains("CreateThosePlus { by: Passive"), "{a}");
        assert!(a.contains("n: Additional(N(1))"), "{a}");
        // Chatterfang: "that many" more.
        let b = trees(
            "Legendary Creature — Squirrel Warrior",
            "If one or more tokens would be created under your control, those tokens plus that many 1/1 green Squirrel creature tokens are created instead.",
        );
        assert!(b.contains("n: Additional(ThatMany)"), "{b}");
        // Near miss: "twice that many" more is no count the rulings name;
        // it stays unread.
        let c = trees(
            "Legendary Creature — Squirrel Warrior",
            "If one or more tokens would be created under your control, those tokens plus twice that many 1/1 green Squirrel creature tokens are created instead.",
        );
        assert!(!c.contains("CreateThosePlus"), "{c}");
    }

    #[test]
    fn the_difference_between_power_and_toughness_is_one_object_s_two_stats() {
        // Doran, Besieged by Time ([difference-between], b134).
        let a = trees(
            "Legendary Creature — Treefolk Druid",
            "Whenever a creature you control attacks or blocks, it gets +X/+X until end of turn, where X is the difference between its power and toughness.",
        );
        assert!(a.contains("x: Difference(PowerOf("), "{a}");
        // Jaws of Defeat: "that creature's power and its toughness".
        let b = trees(
            "Enchantment",
            "Whenever a creature you control enters, target opponent loses life equal to the difference between that creature's power and its toughness.",
        );
        assert!(b.contains("n: Difference(PowerOf("), "{b}");
        // Near miss: two objects' stats (Lady Loki) bound the dig's card
        // to the cast spell, so they stay unread.
        let c = trees(
            "Legendary Creature — God Villain",
            "Whenever you cast your first instant, sorcery, or Villain spell each turn, exile it, then exile cards from the top of your library until you exile a nonland card. This creature deals damage to each opponent equal to the difference between that spell's mana value and that nonland card's mana value. You may cast that card without paying its mana cost.",
        );
        assert!(!c.contains("Difference("), "{c}");
    }

    #[test]
    fn vivid_counts_the_colors_among_permanents_you_control() {
        // Wildvine Pummeler, Puca's Eye ([colors-among], b134).
        let a = trees(
            "Creature — Giant Berserker",
            "Vivid — This spell costs {1} less to cast for each color among permanents you control.",
        );
        assert!(a.contains("per: NumberOfColors(ColorsOf("), "{a}");
        let b = trees(
            "Artifact",
            "{3}, {T}: Draw a card. Activate only if there are five colors among permanents you control.",
        );
        assert!(b.contains("AmountIs { n: NumberOfColors(ColorsOf("), "{b}");
        assert!(b.contains("op: Eq, value: N(5)"), "{b}");
        // Near miss: "two or more colors" is a bound below, not a count
        // said as printed; it stays unread.
        let c = trees(
            "Artifact",
            "{3}, {T}: Draw a card. Activate only if there are two or more colors among permanents you control.",
        );
        assert!(!c.contains("NumberOfColors"), "{c}");
    }

    #[test]
    fn protection_from_each_color_among_permanents_you_control() {
        // Empty-Shrine Kannushi ([colors-among], b134).
        let a = trees(
            "Creature — Human Cleric",
            "This creature has protection from each color among permanents you control.",
        );
        assert!(
            a.contains("param: Some(Color(ColorsOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Permanent), posts: [Controller(You)]"),
            "{a}"
        );
        // Near miss: "each of its colors" stays the object's own.
        let b = trees(
            "Creature — Human Cleric",
            "This creature has protection from each of its colors.",
        );
        assert!(b.contains("ColorsOf(Objects { quant: Itself"), "{b}");
    }
}

#[cfg(test)]
mod round_b136 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn fewer_counters_on_it_bounds_the_count_from_above() {
        // Evolved Spinoderm, Faithbound Judge ([fewer-counters-on]).
        let a = trees(
            "Creature — Phyrexian Beast",
            "This creature has trample as long as it has two or fewer oil counters on it. Otherwise, it has hexproof.",
        );
        assert!(
            a.contains("kind: Some(Counter(Some(\"oil\")))")
                && a.contains("op: Le, value: N(2) }, then: [Modify")
                && a.contains("cond: Not(AmountIs"),
            "{a}"
        );
        // Near miss: the count is of counters on the object itself; on
        // another object it is not this arm's.
        let b = trees(
            "Creature — Phyrexian Beast",
            "This creature has trample as long as it has two or fewer oil counters on target creature.",
        );
        assert!(!b.contains("op: Le"), "{b}");
    }

    #[test]
    fn source_deals_that_damage_is_a_redirect() {
        // Jade Monolith, Harsh Judgment ([source-deals-that-damage]).
        let a = trees(
            "Artifact",
            "{1}: The next time a source of your choice would deal damage to target creature this turn, that source deals that damage to you instead.",
        );
        assert!(a.contains("then: [RedirectDamage([Player(You)])]"), "{a}");
        let b = trees(
            "Enchantment",
            "If an instant or sorcery spell of the chosen color would deal damage to you, it deals that damage to its controller instead.",
        );
        assert!(
            b.contains("instead: [RedirectDamage([Player(ControllerOf(Objects { quant: Bound(0)"),
            "{b}"
        );
        // Near miss: a subject that is no reference back to the replaced
        // event's source is another source, not a redirect.
        let c = trees(
            "Artifact",
            "{1}: The next time a source of your choice would deal damage to target creature this turn, target creature you control deals that damage to you instead.",
        );
        assert!(!c.contains("RedirectDamage"), "{c}");
    }

    #[test]
    fn next_time_damage_would_be_dealt_is_from_any_source() {
        // Mirrorwood Treefolk ([damage-would-be-dealt], [next-time-redirect]).
        let a = trees(
            "Creature — Treefolk",
            "{2}{R}{W}: The next time damage would be dealt to this creature this turn, that damage is dealt to any target instead.",
        );
        assert!(
            a.contains("NextTime { event: DealsDamageTo { what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Source)"),
            "{a}"
        );
        // Near miss: combat damage is another event, which this arm must
        // not read as damage of every kind.
        let b = trees(
            "Creature — Treefolk",
            "{2}{R}{W}: The next time combat damage would be dealt to this creature this turn, that damage is dealt to any target instead.",
        );
        assert!(!b.contains("NextTime { event: DealsDamageTo"), "{b}");
    }

    #[test]
    fn all_damage_this_turn_is_redirected_for_the_turn() {
        // Sivvi's Valor, Kjeldoran Royal Guard, Kor Chant
        // ([redirect-this-turn]).
        let a = trees(
            "Instant",
            "All damage that would be dealt to target creature this turn is dealt to you instead.",
        );
        assert!(
            a.contains("During { dur: ThisTurn, then: [Replacement { event: DealsDamageTo {")
                && a.contains("instead: [RedirectDamage([Player(You)])]"),
            "{a}"
        );
        let b = trees(
            "Creature — Human Soldier",
            "{T}: All combat damage that would be dealt to you by unblocked creatures this turn is dealt to this creature instead.",
        );
        assert!(
            b.contains("Replacement { event: DealsCombatDamageTo {"),
            "{b}"
        );
        let c = trees(
            "Instant",
            "All damage that would be dealt this turn to target creature you control by a source of your choice is dealt to another target creature instead.",
        );
        assert!(c.contains("During { dur: ThisTurn"), "{c}");
        // Near miss: with no duration a spell's redirect lasts until the
        // end of the game (CR 611.2a), which is not this arm's; it needs
        // "this turn".
        let d = trees(
            "Instant",
            "All damage that would be dealt to target creature is dealt to you instead.",
        );
        assert!(!d.contains("During"), "{d}");
    }

    #[test]
    fn excess_damage_is_the_damages_own() {
        // Flame Spill ([excess-dealt-instead]).
        let a = trees(
            "Sorcery",
            "This spell deals 4 damage to target creature. Excess damage is dealt to that creature's controller instead.",
        );
        assert!(
            a.contains("excess_to: Some([Player(ControllerOf(Objects { quant: Bound(0)"),
            "{a}"
        );
        // Near miss: with no damage before it, the sentence modifies
        // nothing and the line is refused.
        let b = trees(
            "Sorcery",
            "Destroy target creature. Excess damage is dealt to that creature's controller instead.",
        );
        assert!(!b.contains("RedirectDamage"), "{b}");
    }
}

#[cfg(test)]
mod round_b137 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> String {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        format!(
            "{:?}",
            read_face(&face, "Some Card")
                .iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn an_instead_on_its_own_line_restates_the_line_before() {
        // Summary Judgment ([instead-subject]).
        let a = trees(
            "Instant",
            "Some Card deals 3 damage to target tapped creature.\nAddendum — If you cast this spell during your main phase, it deals 5 damage instead.",
        );
        assert!(
            a.contains("Instead { cond: CastDuring(Main(Yours)), then: [Damage { source: Some(Objects { quant: SelfRef"),
            "{a}"
        );
        // Near miss: an `Instead` after another effect of its own line
        // restates that effect, never the line before's damage, so its "it"
        // is not this card.
        let b = trees(
            "Instant",
            "Some Card deals 3 damage to target tapped creature.\nAddendum — Target creature you control gets +1/+0 until end of turn. If you cast this spell during your main phase, it deals 5 damage to any target instead.",
        );
        assert!(b.contains("Instead {"), "{b}");
        assert!(
            !b.contains("then: [Damage { source: Some(Objects { quant: SelfRef"),
            "{b}"
        );
    }

    #[test]
    fn the_next_time_binds_its_own_event() {
        // Aegis of Honor ([next-time-binds-event]).
        let a = trees(
            "Enchantment",
            "{1}: The next time an instant or sorcery spell would deal damage to you this turn, that spell deals that damage to its controller instead.",
        );
        assert!(
            a.contains("effect: [NextTime { event: DealsDamageTo { what: Objects { quant: One")
                && a.contains("ControllerOf(Objects { quant: Bound(0)")
                && !a.contains("With {"),
            "{a}"
        );
        // Near miss: a source "of your choice" is chosen as the effect is
        // created (CR 609.7a), so the ability binds it, not the event.
        let b = trees(
            "Enchantment",
            "{1}: The next time an instant or sorcery spell of your choice would deal damage to you this turn, that spell deals that damage to its controller instead.",
        );
        assert!(
            b.contains("effect: [With { bind: [Objects { quant: One") && b.contains("NextTime"),
            "{b}"
        );
    }

    #[test]
    fn fewer_than_and_exactly_n_counters_on_it() {
        // Runaway Steam-Kin, Ayara's Oathsworn ([fewer-counters-on]).
        let a = trees(
            "Creature — Elemental",
            "Whenever you cast a red spell, if this creature has fewer than three +1/+1 counters on it, put a +1/+1 counter on this creature.",
        );
        assert!(a.contains("op: Lt, value: N(3)"), "{a}");
        let b = trees(
            "Creature — Human Knight",
            "Whenever this creature deals combat damage to a player, if it has fewer than four +1/+1 counters on it, put a +1/+1 counter on it. Then if it has exactly four +1/+1 counters on it, search your library for a card, put it into your hand, then shuffle.",
        );
        assert!(
            b.contains("op: Lt, value: N(4)") && b.contains("op: Eq, value: N(4)"),
            "{b}"
        );
        // Near miss: counters on another object are not this arm's.
        let c = trees(
            "Creature — Elemental",
            "Whenever you cast a red spell, if this creature has fewer than three +1/+1 counters on target creature, put a +1/+1 counter on this creature.",
        );
        assert!(!c.contains("op: Lt"), "{c}");
    }

    #[test]
    fn the_chosen_cards_after_a_choice_per_opponent_are_every_card_chosen() {
        // Ensign Pavel Chekov ([each-player-chose], [title-surname-short-name]).
        let a = trees(
            "Creature — Human",
            "When this creature enters, each opponent exiles the top three cards of their library. For each opponent, choose a land card that player owns exiled this way. You may play the chosen cards for as long as they remain exiled.",
        );
        assert!(
            a.contains("ForEach { order: Leading, each: Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Opponent), posts: [], or: None } }, then: [Choose(Objects(Objects { quant: One")
                && a.contains("quant: Each, filter: Filter { alts: [], kind: Some(Card), posts: [Marked(Chosen)]"),
            "{a}"
        );
        // Near miss: "the exiled cards" are every card exiled, not the
        // chosen ones.
        let b = trees(
            "Creature — Human",
            "When this creature enters, each opponent exiles the top three cards of their library. For each opponent, choose a land card that player owns exiled this way. You may play the exiled cards for as long as they remain exiled.",
        );
        assert!(
            !b.contains(
                "quant: Each, filter: Filter { alts: [], kind: Some(Card), posts: [Marked(Exiled)]"
            ),
            "{b}"
        );
        assert!(b.contains("Choose(Objects"), "{b}");
    }

    #[test]
    fn double_a_life_total_is_twice_it() {
        // Live Long and Prosper, Beacon of Immortality ([double-life-total]).
        let a = trees("Sorcery", "Double your life total.");
        assert!(
            a.contains("LifeTotalBecomes { who: You, n: Twice(LifeTotal(You)) }"),
            "{a}"
        );
        let b = trees("Instant", "Double target player's life total.");
        assert!(
            b.contains("LifeTotalBecomes { who: Target, n: Twice(LifeTotal(That)) }"),
            "{b}"
        );
        // Near miss: a life total is "life total", not "life".
        let c = trees("Sorcery", "Double your life.");
        assert!(!c.contains("LifeTotalBecomes"), "{c}");
    }

    #[test]
    fn a_counter_on_it_is_a_counter_of_any_kind() {
        // Demon Wall, Revelation of Power ([has-a-counter]).
        let a = trees(
            "Creature — Demon Wall",
            "As long as this creature has a counter on it, it can attack as though it didn't have defender.",
        );
        assert!(a.contains("cond: HasCounter { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, kind: None }"), "{a}");
        // Near miss: a counter on another object is not this arm's.
        let b = trees(
            "Creature — Demon Wall",
            "As long as this creature has a counter on target creature, it can attack as though it didn't have defender.",
        );
        assert!(!b.contains("HasCounter"), "{b}");
    }

    #[test]
    fn no_counters_is_none_of_any_kind() {
        // Damning Verdict, Hazardous Conditions (b138): "no" is no kind.
        let a = trees("Sorcery", "Destroy all creatures with no counters on them.");
        assert!(a.contains("posts: [Not(WithCounter(None))]"), "{a}");
        // Near miss: a named kind in the same place stays a kind.
        let b = trees(
            "Sorcery",
            "Destroy all creatures with stun counters on them.",
        );
        assert!(b.contains("WithCounter(Some(") && b.contains("stun"), "{b}");
        // Hindervines: none of a named kind.
        let c = trees(
            "Sorcery",
            "Destroy all creatures with no stun counters on them.",
        );
        assert!(
            c.contains("posts: [Not(WithCounter(Some(") && c.contains("stun"),
            "{c}"
        );
    }

    #[test]
    fn if_it_was_dealt_damage_this_turn() {
        // Sold Out, Wall of Resistance ([was-dealt-damage-if]).
        let a = trees(
            "Instant",
            "Exile target creature. If it was dealt damage this turn, create a Clue token.",
        );
        assert!(
            a.contains("cond: Past(Is { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [], or: None } }, filter: Filter { alts: [], kind: None, posts: [WasDealtDamageThisTurn { by: None, combat: false }]"),
            "{a}"
        );
        // The card itself is still where it was: present tense (b138).
        let w = trees(
            "Creature — Wall",
            "At the beginning of each end step, if this creature was dealt damage this turn, put a +0/+1 counter on it.",
        );
        assert!(w.contains("Is { what: Objects { quant: SelfRef"), "{w}");
        assert!(!w.contains("Past(Is"), "{w}");
        // Near miss: damage by a named source is another post's.
        let b = trees(
            "Instant",
            "Exile target creature. If it was dealt damage by a creature this turn, create a Clue token.",
        );
        assert!(!b.contains("WasDealtDamageThisTurn { by: None"), "{b}");
    }

    #[test]
    fn colours_then_types_are_each_colour_with_each_type() {
        // Mindsparker, Essence Burn ([colours-by-types]).
        let a = trees(
            "Creature — Elemental",
            "Whenever an opponent casts a white or blue instant or sorcery spell, this creature deals 2 damage to that player.",
        );
        assert!(
            a.contains("alts: [[Color(White), Type(\"instant\")], [Color(White), Type(\"sorcery\")], [Color(Blue), Type(\"instant\")], [Color(Blue), Type(\"sorcery\")]]"),
            "{a}"
        );
        // Near miss: a subtype after the second "or" is an alternative of
        // its own, not one each colour takes.
        let b = trees(
            "Creature — Elemental",
            "Whenever an opponent casts a white or blue instant or Wizard spell, this creature deals 2 damage to that player.",
        );
        assert!(!b.contains("[Color(White), Subtype(\"wizard\")]"), "{b}");
    }

    #[test]
    fn draw_another_card_is_an_additional_card() {
        // Hymn of the Faller, Imoen ([another-card]).
        let a = trees(
            "Enchantment",
            "At the beginning of your end step, draw a card. Draw another card if you control an artifact.",
        );
        assert!(
            a.contains("then: [Draw { who: You, n: Additional(N(1)) }]"),
            "{a}"
        );
        // Near miss: "another two cards" is not one more card.
        let b = trees("Sorcery", "Draw a card. Draw another two cards.");
        assert!(!b.contains("Additional(N(1))"), "{b}");
    }

    #[test]
    fn becomes_the_chosen_color() {
        // Puca's Eye, Foraging Wickermaw ([becomes-that-color]).
        let a = trees(
            "Artifact",
            "When this artifact enters, draw a card, then choose a color. This artifact becomes the chosen color.",
        );
        assert!(a.contains("types: [ColorFrom(Chosen)]"), "{a}");
        // Near miss: several chosen colors are not one.
        let b = trees(
            "Artifact",
            "When this artifact enters, draw a card, then choose a color. This artifact becomes the chosen colors.",
        );
        assert!(!b.contains("ColorFrom(Chosen)"), "{b}");
    }
}

#[cfg(test)]
mod round_b138 {
    use super::*;

    fn lines(name: &str, type_line: &str, text: &str) -> Vec<Line> {
        let face = Face {
            name,
            type_line,
            text,
        };
        read_face(&face, name)
    }

    fn trees(name: &str, type_line: &str, text: &str) -> String {
        let ls = lines(name, type_line, text);
        format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn a_card_named_in_the_plural_is_they() {
        // The Notary Hobbits, Tom, Bert, and William, Ran and Shaw,
        // Spiders-Man ([plural-self-name]).
        let self_ref = "Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }";
        let hobbits = "When The Notary Hobbits enter, if they're not a token, create two tokens that are copies of them, except the tokens aren't legendary.";
        let a = trees(
            "The Notary Hobbits",
            "Legendary Creature — Halfling",
            hobbits,
        );
        assert!(
            a.contains(&format!(
                "Not(Is {{ what: {self_ref}, filter: Filter {{ alts: [], kind: Some(Token)"
            )),
            "{a}"
        );
        let tom = "When Tom, Bert, and William die, if they were a creature, return them to the battlefield. They're an artifact. (They're no longer a creature.)";
        let b = trees("Tom, Bert, and William", "Legendary Creature — Troll", tom);
        assert!(b.contains(&format!("Past(Is {{ what: {self_ref}")), "{b}");
        assert!(
            b.contains(&format!(
                "IsNow {{ what: {self_ref}, types: [Type(\"artifact\")]"
            )),
            "{b}"
        );
        let ran = "When Ran and Shaw enter, if you cast them, draw a card.";
        let c = trees("Ran and Shaw", "Legendary Creature — Human Dragon", ran);
        assert!(c.contains(&format!("YouCastIt({self_ref})")), "{c}");
        let spiders = "When Spiders-Man, Heroic Horde enters, if they were cast using web-slinging, you gain 3 life.";
        let d = trees(
            "Spiders-Man, Heroic Horde",
            "Legendary Creature — Spider Human Hero",
            spiders,
        );
        assert!(d.contains(&format!("CastUsing {{ what: {self_ref}")), "{d}");
        // Each round-trips through the named rewrite.
        for (name, text) in [
            ("The Notary Hobbits", hobbits),
            ("Tom, Bert, and William", tom),
            ("Spiders-Man, Heroic Horde", spiders),
        ] {
            for l in lines(name, "Legendary Creature", text) {
                assert!(matches!(l.round_trip(), Some(Ok(()))), "{name}: {}", l.text);
            }
        }
    }

    #[test]
    fn plural_self_needs_the_card_on_the_line() {
        // Near miss: "they're" of other objects, on a line that doesn't
        // name the card, is never rewritten as the card.
        let toks = unparse::line_tokens("They're not legendary.");
        assert_eq!(plural_self(&toks), toks);
        let named = unparse::line_tokens("When ~ enter, if they're not a token, draw a card.");
        assert!(
            plural_self(&named)
                .iter()
                .filter(|t| **t == lex::Tok::SelfRef)
                .count()
                == 2
        );
    }

    #[test]
    fn saddles_a_mount_or_crews_a_vehicle_during_a_step() {
        // Canyon Vaulter, Reckless Velocitaur, Dovin's Acuity
        // ([saddles-or-crews]).
        let a = trees(
            "Canyon Vaulter",
            "Creature — Kor Pilot",
            "Whenever this creature saddles a Mount or crews a Vehicle during your main phase, that Mount or Vehicle gains flying until end of turn.",
        );
        assert!(a.contains("saddle: true"), "{a}");
        assert!(a.contains("saddle: false"), "{a}");
        assert!(a.contains("cond: InStep(Main(Yours))"), "{a}");
        assert!(a.contains("quant: Bounds([Bound(1), Bound(0)])"), "{a}");
        // Near miss: "during" before what is no step is refused.
        let b = trees(
            "Dovin's Acuity",
            "Enchantment",
            "Whenever you cast an instant spell during your second turn, you may return this enchantment to its owner's hand.",
        );
        assert!(b.contains("[None]"), "{b}");
    }

    #[test]
    fn they_are_zombies_in_addition_to_their_other_types() {
        // Grimoire of the Dead, Shilgengar ([they-are-in-addition]).
        let text = "{T}, Sacrifice this artifact: Put all creature cards from all graveyards onto the battlefield under your control. They're black Zombies in addition to their other colors and types.";
        let ls = lines("Grimoire", "Artifact", text);
        let a = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(a.contains("IsNow { what: Objects { quant: Bound(0)"), "{a}");
        assert!(
            a.contains("types: [Color(Black), Subtype(\"zombie\")], keeps: OtherColorsAndTypes"),
            "{a}"
        );
        assert!(
            ls.iter().all(|l| matches!(l.round_trip(), Some(Ok(())))),
            "{a}"
        );
        // Near miss: one object still needs its article.
        let b = trees(
            "Grimoire",
            "Artifact",
            "{T}, Sacrifice this artifact: Return target creature card from your graveyard to the battlefield. It's black Zombie in addition to its other colors and types.",
        );
        assert!(b.contains("[None]"), "{b}");
    }

    #[test]
    fn didnt_enter_this_turn() {
        // Cactuar ([didnt-enter-this-turn]).
        let text = "At the beginning of your end step, if this creature didn't enter the battlefield this turn, return it to its owner's hand.";
        let ls = lines("Cactuar", "Creature — Cactus", text);
        let a = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(
            a.contains("Not(DidThisTurn(Enters { what: Objects { quant: SelfRef"),
            "{a}"
        );
        assert!(
            ls.iter().all(|l| matches!(l.round_trip(), Some(Ok(())))),
            "{a}"
        );
        // Near miss: under a player's control is another test, not read here.
        let b = trees(
            "Cactuar",
            "Creature — Cactus",
            "At the beginning of your end step, if this creature didn't enter the battlefield under your control this turn, return it to its owner's hand.",
        );
        assert!(b.contains("[None]"), "{b}");
    }

    #[test]
    fn a_state_after_a_state() {
        // Item Shopkeep ([state-after-state]).
        let a = trees(
            "Item Shopkeep",
            "Creature — Human",
            "Whenever you attack, target attacking equipped creature gains menace until end of turn.",
        );
        assert!(
            a.contains("alts: [[State(Attacking), State(Equipped), Type(\"creature\")]]"),
            "{a}"
        );
        // Near miss: with no quantifier before the first state, "equipped
        // creature" is still the one this Equipment equips.
        let b = trees(
            "Item Shopkeep",
            "Artifact — Equipment",
            "Equipped creature gets +1/+0.",
        );
        assert!(b.contains("quant: Equipped"), "{b}");
        let c = trees(
            "Item Shopkeep",
            "Artifact — Equipment",
            "Attacking equipped creature gets +1/+0.",
        );
        assert!(!c.contains("State(Equipped)"), "{c}");
    }

    #[test]
    fn cant_attack_a_player_or_block() {
        // Storm, Windrider ([cant-attack-or-block]).
        let text = "Creatures with flying can't attack you or block creatures you control.";
        let ls = lines(
            "Storm, Windrider",
            "Legendary Creature — Human Mutant Hero",
            text,
        );
        let a = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(
            a.contains("rule: CantAttackPlayer(You) }, Restrict {"),
            "{a}"
        );
        assert!(a.contains("rule: CantBlockAny(Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(You)]"), "{a}");
        assert!(
            ls.iter().all(|l| matches!(l.round_trip(), Some(Ok(())))),
            "{a}"
        );
        // Near miss: "or block" with no player before it is "can't attack
        // or block", another rule.
        let b = trees(
            "Storm",
            "Creature",
            "Creatures with flying can't attack or block creatures you control.",
        );
        assert!(!b.contains("CantAttackPlayer"), "{b}");
    }

    #[test]
    fn cant_be_the_target_of_spells_or_abilities_from_sources() {
        // Mercenary Informer, Thrun, Species 8472 ([cant-be-target-of]).
        let a = trees(
            "Mercenary Informer",
            "Creature — Human Rebel Mercenary",
            "This creature can't be the target of black spells or abilities from black sources.",
        );
        assert!(
            a.contains("CantBeTargetOf(Filter { alts: [[Color(Black)]], kind: Some(Spell), posts: [], or: Some(Filter { alts: [], kind: Some(Ability), posts: [FromSource([Color(Black)])]"),
            "{a}"
        );
        let text = "Thrun can't be the target of nongreen spells your opponents control or abilities from nongreen sources your opponents control.";
        let ls = lines("Thrun", "Legendary Creature — Troll Shaman", text);
        let b = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(b.contains("kind: Some(Ability), posts: [FromSource([NonColor(Green)]), Controller(EachOpponent)]"), "{b}");
        assert!(
            ls.iter().all(|l| matches!(l.round_trip(), Some(Ok(())))),
            "{b}"
        );
        // Near miss: what targets must be spells or abilities.
        let c = trees(
            "Bartel",
            "Creature",
            "This creature can't be the target of creatures.",
        );
        assert!(!c.contains("CantBeTargetOf"), "{c}");
        // Near miss: a source of another color is not the spells' color
        // said twice, so nothing is split.
        let d = trees(
            "Mercenary Informer",
            "Creature",
            "This creature can't be the target of black spells or abilities from white sources.",
        );
        assert!(
            !d.contains("kind: Some(Spell), posts: [], or: Some("),
            "{d}"
        );
    }

    #[test]
    fn n_or_more_counters_of_any_kind() {
        // Warden of the Inner Sky, Gavel of the Righteous ([fewer-counters-on]).
        let text = "As long as this creature has three or more counters on it, it has flying and vigilance.";
        let ls = lines("Warden of the Inner Sky", "Creature — Human Soldier", text);
        let a = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(
            a.contains("kind: Some(Counter(None)), posts: [On(Objects { quant: SelfRef"),
            "{a}"
        );
        assert!(a.contains("op: Ge, value: N(3)"), "{a}");
        assert!(
            ls.iter().all(|l| matches!(l.round_trip(), Some(Ok(())))),
            "{a}"
        );
        // Near miss: a kind is still read as the kind.
        let b = trees(
            "Warden",
            "Creature",
            "As long as this creature has three or more +1/+1 counters on it, it has flying.",
        );
        assert!(!b.contains("Counter(None)"), "{b}");
    }

    #[test]
    fn a_counter_is_removed_from() {
        // Aeon Chronicler, Chandra, Fire Artisan ([counters-removed]).
        let text =
            "Whenever a time counter is removed from this card while it's exiled, draw a card.";
        let ls = lines("Aeon Chronicler", "Creature — Avatar", text);
        let a = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        assert!(
            a.contains("While { event: CountersRemoved { counters: Objects { quant: One"),
            "{a}"
        );
        assert!(
            a.contains("cond: In { what: Objects { quant: SelfRef"),
            "{a}"
        );
        assert!(
            ls.iter().all(|l| matches!(l.round_trip(), Some(Ok(())))),
            "{a}"
        );
        let b = trees(
            "Chandra",
            "Legendary Planeswalker — Chandra",
            "Whenever one or more loyalty counters are removed from Chandra, she deals that much damage to target opponent.",
        );
        assert!(
            b.contains("CountersRemoved { counters: Objects { quant: AtLeast(N(1))"),
            "{b}"
        );
        // Near miss: "removed" with no counters said is not this event.
        let c = trees(
            "Chandra",
            "Creature",
            "Whenever a creature is removed from combat, draw a card.",
        );
        assert!(!c.contains("CountersRemoved"), "{c}");
    }
}

#[cfg(test)]
mod round_b139 {
    use super::*;

    fn lines(name: &str, type_line: &str, text: &str) -> Vec<Line> {
        let face = Face {
            name,
            type_line,
            text,
        };
        read_face(&face, name)
    }

    fn trees(name: &str, type_line: &str, text: &str) -> String {
        let ls = lines(name, type_line, text);
        format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        )
    }

    fn round_trips(name: &str, type_line: &str, text: &str) {
        for l in lines(name, type_line, text) {
            assert!(matches!(l.round_trip(), Some(Ok(()))), "{name}: {}", l.text);
        }
    }

    #[test]
    fn a_colour_or_colour_non_type_excludes_the_type_from_both() {
        // Display of Dominance ([colour-or-colour-non]).
        let text = "Destroy target blue or black noncreature permanent.";
        let a = trees("Some Card", "Instant", text);
        assert!(
            a.contains(
                "alts: [[Color(Blue), Non(\"creature\")], [Color(Black), Non(\"creature\")]]"
            ),
            "{a}"
        );
        round_trips("Some Card", "Instant", text);
        // Near miss: an alternative that is no colour alone keeps its words.
        let b = trees(
            "Some Card",
            "Instant",
            "Destroy target tapped or black noncreature permanent.",
        );
        assert!(
            b.contains("alts: [[State(Tapped)], [Color(Black), Non(\"creature\")]]"),
            "{b}"
        );
    }

    #[test]
    fn when_you_do_after_an_if_is_the_ifs() {
        // Regenerations Restored, Lavabrink Floodgates, Blood Spatter
        // Analysis, Ezio ([reflexive-in-if]).
        let text = "At the beginning of your upkeep, draw a card. Then if this enchantment has no time counters on it, exile it. When you do, take an extra turn after this one.";
        let a = trees("Some Card", "Enchantment", text);
        assert!(
            a.contains("then: [Exile(Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }), WhenYouDo(["),
            "{a}"
        );
        round_trips("Some Card", "Enchantment", text);
        // Near miss: an effect after the "if" is what "you do" names, so
        // the reflexive trigger stays outside the "if".
        let b = trees(
            "Some Card",
            "Enchantment",
            "At the beginning of your upkeep, draw a card. If you control an artifact, draw a card. Then exile this enchantment. When you do, take an extra turn after this one.",
        );
        assert!(b.contains("then: [Draw { who: You, n: N(1) }] }"), "{b}");
        assert!(
            b.contains("posts: [], or: None } }), WhenYouDo([ExtraTurn"),
            "{b}"
        );
    }
}

#[cfg(test)]
mod round_b139_sacrificed {
    use super::*;

    fn trees(text: &str) -> (String, Vec<Line>) {
        let face = Face {
            name: "Some Card",
            type_line: "Artifact",
            text,
        };
        let ls = read_face(&face, "Some Card");
        let t = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        (t, ls)
    }

    #[test]
    fn sacrificed_this_turn_is_done_this_turn() {
        // Obsessive Pursuit, Pyre-Sledge Arsonist, Korvold
        // ([sacrificed-this-turn]).
        let (a, ls) = trees("{1}, {T}: This artifact deals X damage to any target, where X is the number of permanents you've sacrificed this turn.");
        assert!(
            a.contains("DoneThisTurn { who: You, verbs: [Sacrificed] }"),
            "{a}"
        );
        for l in ls {
            assert!(matches!(l.round_trip(), Some(Ok(()))), "{}", l.text);
        }
        // Near miss: "this way" is the sacrifice the ability made, no
        // action of the turn.
        let (b, _) = trees("{1}, {T}: This artifact deals X damage to any target, where X is the number of permanents you've sacrificed this way.");
        assert!(!b.contains("DoneThisTurn"), "{b}");
    }
}

#[cfg(test)]
mod round_b139_each_of {
    use super::*;

    fn trees(text: &str) -> (String, Vec<Line>) {
        let face = Face {
            name: "Some Card",
            type_line: "Creature — Human",
            text,
        };
        let ls = read_face(&face, "Some Card");
        let t = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        (t, ls)
    }

    #[test]
    fn each_of_a_count_is_that_count() {
        // Garnet, Dyadrine, Chandra, Legacy of Fire ([each-of-chosen]).
        for (text, quant) in [
            ("Whenever this creature attacks, you may remove a lore counter from each of any number of Sagas you control.", "quant: AnyNumber"),
            ("Whenever you attack, you may remove a +1/+1 counter from each of two creatures you control.", "quant: N(N(2))"),
        ] {
            let (a, ls) = trees(text);
            assert!(a.contains(&format!("from: Objects {{ {quant}")), "{a}");
            for l in ls {
                assert!(matches!(l.round_trip(), Some(Ok(()))), "{}", l.text);
            }
        }
        // Near miss: "each of" a set with no count is no choice of how many.
        let (b, _) = trees("Whenever you attack, remove a +1/+1 counter from each of one or more creatures you control.");
        assert!(!b.contains("RemoveCounters"), "{b}");
    }
}

#[cfg(test)]
mod rulebreaker {
    use super::*;
    use ast::*;

    fn lines(name: &str, text: &str) -> Vec<Line> {
        read_face(
            &Face {
                name,
                type_line: "Legendary Creature — Human",
                text,
            },
            name,
        )
    }

    #[test]
    fn a_rulebreaker_reads_as_the_deck_rules_it_changes_and_says_them_again() {
        let l = lines(
            "The Unluckiest Planeswalker",
            "Rulebreaker — A deck with this commander can have Aura cards of any color identity and any basic land cards.",
        );
        let Ok(Ability::Labelled { ability, .. }) = &l[0].parsed else {
            panic!("{}", l[0].text)
        };
        let Ability::Static(s) = &**ability else {
            panic!("{ability:?}")
        };
        assert!(
            matches!(&s[..], [Static::DeckWith { commander: CommanderSaid::ThisCommander, rules }]
            if matches!(&rules[..], [
                DeckRule::AnyIdentity { said: AnyIdentitySaid::OfAnyColorIdentity, .. },
                DeckRule::AnyIdentity { said: AnyIdentitySaid::Any, .. },
            ]))
        );
        assert!(matches!(l[0].round_trip(), Some(Ok(()))));
    }

    /// No card data says who is a trans character, and a set allowlist is
    /// a rule about printings: both must stay unread, so a deck under them
    /// is judged by no one rather than wrongly.
    #[test]
    fn a_rulebreaker_no_card_data_decides_does_not_parse() {
        for (name, text) in [
            (
                "Alesha, Who Makes History",
                "Rulebreaker — A deck with Alesha as commander can have trans characters of any color identity and any basic land cards.",
            ),
            (
                "The Mystery Booster",
                "Rulebreaker companion — A deck with this commander or companion can have ONLY cards from any Mystery Booster set and playtest cards of any color identity, as well as any basic land cards.",
            ),
        ] {
            assert!(lines(name, text)[0].parsed.is_err(), "{name}");
        }
    }
}

#[cfg(test)]
mod round_b141 {
    use super::*;

    fn trees(type_line: &str, text: &str) -> (String, Vec<Line>) {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        let ls = read_face(&face, "Some Card");
        let t = format!(
            "{:?}",
            ls.iter()
                .map(|l| l.parsed.as_ref().ok())
                .collect::<Vec<_>>()
        );
        (t, ls)
    }

    #[test]
    fn that_many_tokens_created_instead_are_the_replaced_tokens_as_another_token() {
        // Draconic Visitor, Divine Visitation, Holo-Engineer
        // ([tokens-created-as]).
        let (a, ls) = trees(
            "Enchantment",
            "If one or more artifact tokens would be created under your control, that many 5/5 red Dragon creature tokens with flying are created instead.",
        );
        assert!(
            a.contains("instead: [CreateThoseAs { by: Passive, n: ThatMany, token: Token {"),
            "{a}"
        );
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: a number other than "that many" is no count of the
        // replaced tokens.
        let (_, ls) = trees(
            "Enchantment",
            "If one or more artifact tokens would be created under your control, two 5/5 red Dragon creature tokens with flying are created instead.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn cards_drawn_this_way_are_the_cards_the_draw_before_drew() {
        // Rise of the Deathbringer, Read the Runes, Ancient Excavation
        // ([drawn-this-way]).
        let (a, ls) = trees(
            "Sorcery",
            "Draw two cards. You lose life equal to the number of cards drawn this way.",
        );
        assert!(a.contains("posts: [Marked(Drawn)]"), "{a}");
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: "drawn" with no "this way" is no mark of the draw before.
        let (b, _) = trees(
            "Sorcery",
            "Draw two cards. For each card drawn, discard a card.",
        );
        assert!(!b.contains("Marked(Drawn)"), "{b}");
    }

    #[test]
    fn a_list_of_three_tokens_is_three_creates() {
        // Bestial Menace, Trostani's Summoner, Triplicate Titan ([token-list]).
        let (a, ls) = trees(
            "Sorcery",
            "Create a 1/1 green Snake creature token, a 2/2 green Wolf creature token, and a 3/3 green Elephant creature token.",
        );
        assert_eq!(a.matches("Create { who: You, n: N(1)").count(), 3, "{a}");
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: ", or" before the last is a choice, never all three.
        let (_, ls) = trees(
            "Sorcery",
            "Create a Clue token, a Food token, or a Treasure token.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn cast_both_is_each_cast_this_turn() {
        // Eshki Dragonclaw, Fae Offering ([cast-both]).
        let (a, ls) = trees(
            "Enchantment",
            "At the beginning of each end step, if you've cast both a creature spell and a noncreature spell this turn, draw a card.",
        );
        assert!(a.contains("And([DidThisTurn(Casts { who: You"), "{a}");
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: "haven't cast both" is not "cast neither", so no `And`
        // of the two casts.
        let (_, ls) = trees(
            "Enchantment",
            "At the beginning of each end step, if you haven't cast both a creature spell and a noncreature spell this turn, draw a card.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn died_under_an_opponents_control_is_one_an_opponent_controlled() {
        // Sidequest: Hunt the Mark ([died-under]).
        let (a, ls) = trees(
            "Enchantment",
            "At the beginning of your end step, if a creature died under an opponent's control this turn, draw a card.",
        );
        assert!(a.contains("DidThisTurn(Dies(Objects { quant: One, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(AnOpponent)]"), "{a}");
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: "their control" names no player the condition has.
        let (_, ls) = trees(
            "Enchantment",
            "At the beginning of each end step, if a creature died under their control this turn, draw a card.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn it_dies_under_your_control_is_the_referent_you_controlled_as_it_died() {
        // Desperate Measures ([dies-under-your-control]).
        let (a, ls) = trees(
            "Instant",
            "Target creature gets +1/-1 until end of turn. When it dies under your control this turn, draw two cards.",
        );
        assert!(a.contains("DelayedWhen { event: Dies(Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [Controller(You)]"), "{a}");
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: a described creature says "a creature you control dies".
        let (_, ls) = trees(
            "Enchantment",
            "Whenever a creature dies under your control, draw a card.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn spend_to_cast_and_activate_is_either_use() {
        // Woodland Weavemaster ([spend-cast-and-activate]).
        let (a, ls) = trees(
            "Creature — Elf",
            "{T}: Add {G}. Spend this mana only to cast Elf spells and activate abilities of Elf sources.",
        );
        assert!(
            a.contains("[Cast(Objects {") && a.contains("ActivateAbilityOf(Objects {"),
            "{a}"
        );
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: only a cast then an activation, the pair "or" joins.
        let (_, ls) = trees(
            "Creature — Elf",
            "{T}: Add {G}. Spend this mana only to activate abilities of Elf sources and cast Elf spells.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn an_effect_then_when_it_leaves_is_a_delayed_trigger_on_the_leaving() {
        // Mysterio, Master of Illusion ([trailing-when-leaves]).
        let (a, ls) = trees(
            "Creature — Human",
            "When this creature enters, create a 3/3 blue Illusion creature token. Exile that token when this creature leaves the battlefield.",
        );
        assert!(
            a.contains("DelayedWhen { event: Leaves { what: Objects { quant: SelfRef"),
            "{a}"
        );
        assert!(a.contains("then: [Exile(Objects { quant: Bound(0)"), "{a}");
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: only a leaving of the battlefield.
        let (_, ls) = trees(
            "Creature — Human",
            "When this creature enters, create a 3/3 blue Illusion creature token. Exile that token when this creature dies.",
        );
        assert!(ls[0].parsed.is_err());
        // Refused: "its owner's" said before the event would bind the
        // event's object (Portcullis).
        let (_, ls) = trees(
            "Artifact",
            "Whenever a creature enters, exile that creature. Return that card to the battlefield under its owner's control when this artifact leaves the battlefield.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn when_you_do_after_a_replacement_triggers_on_the_replacing_effect() {
        // Head of the Hunt, Nemata, Valentin ([replacement-when-you-do]).
        let (a, ls) = trees(
            "Creature — Elf",
            "If a creature an opponent controls would die, exile it instead. When you do, you may pay {2}. If you do, draw a card.",
        );
        assert!(
            a.contains("instead: [Exile(Objects { quant: Bound(0)"),
            "{a}"
        );
        assert!(a.contains("WhenYouDo([May { who: You, then: [Pay"), "{a}");
        assert!(
            a.contains("IfYouDo([Draw { who: You, n: N(1) }])])] }"),
            "{a}"
        );
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: another trigger after the replacement is no part of it.
        let (_, ls) = trees(
            "Creature — Elf",
            "If a creature an opponent controls would die, exile it instead. When that creature dies this turn, draw a card.",
        );
        assert!(ls[0].parsed.is_err());
    }

    #[test]
    fn dealt_combat_damage_by_is_the_combat_damage_event_this_turn() {
        // Blitzball, Lost Monarch of Ifnir ([dealt-combat-damage-by]).
        let (a, ls) = trees(
            "Enchantment",
            "At the beginning of your end step, if an opponent was dealt combat damage by a legendary creature this turn, draw a card.",
        );
        assert!(
            a.contains("DidThisTurn(DealsCombatDamageTo { what: Objects { quant: One"),
            "{a}"
        );
        assert!(a.contains("to: Player(AnOpponent) })"), "{a}");
        assert!(matches!(ls[0].round_trip(), Some(Ok(()))), "{}", ls[0].text);
        // Near miss: damage of any kind "by" a source is no combat damage.
        let (_, ls) = trees(
            "Enchantment",
            "At the beginning of your end step, if an opponent was dealt damage by a legendary creature this turn, draw a card.",
        );
        assert!(ls[0].parsed.is_err());
    }
}
