//! Every place two surface forms are read into one node and the comparison
//! accepts either. Nothing outside this module builds a choice, so this is
//! the whole list of what the round trip forgives. Each entry says why the
//! forms mean the same: English grammar first (agreement and punctuation,
//! then ellipsis and word order, then back-references, then words the
//! rules read the same with or without), and last the few the
//! Comprehensive Rules make identical, with the rule. Two forms that change
//! what happens in the game are kept apart in the tree instead ("another
//! target" and "a second target", CR 115.3); a form that only words the
//! same thing differently belongs here, not in the tree.

use super::*;

fn alt(o: &mut Out, alts: Vec<Out>) {
    o.0.push(Piece::Alt(alts.into_iter().map(|a| a.0).collect()));
}

fn of(s: &str) -> Out {
    let mut o = Out::default();
    o.w(s);
    o
}

/// Named rewrite [repeat-process-for]: "Then repeat this process for an
/// enchantment and a planeswalker" (Invoke Despair) is the instructions
/// before said again for each, their first object made that kind.
pub fn repeat_process_for(o: &mut Out, spelled: Out, process: Out, kinds: Vec<Out>) {
    let mut said = process;
    said.add(of("repeat this process for"));
    for (i, k) in kinds.into_iter().enumerate() {
        if i > 0 {
            said.add(of("and"));
        }
        said.add(k);
    }
    alt(o, vec![spelled, said]);
}

/// Named rewrite [same-way]: "Players sacrifice creatures and discard
/// cards the same way" (Restore Balance), "Each player discards cards
/// the same way" (Balancing Act) is Balance's choice by the fewest and
/// sacrifice or discard of the rest, said again for each kind.
pub fn same_way(o: &mut Out, spelled: Out, kinds: &[(&str, &str)]) {
    let said = |each: bool| {
        let list: Vec<String> = kinds
            .iter()
            .map(|(v, n)| format!("{v}{} {n}", if each { "s" } else { "" }))
            .collect();
        let subject = if each { "each player" } else { "players" };
        of(&format!("{subject} {} the same way", list.join(" and ")))
    };
    alt(o, vec![spelled, said(false), said(true)]);
}

fn any_of(o: &mut Out, forms: &[&str]) {
    alt(o, forms.iter().map(|s| of(s)).collect());
}

/// "with the same mana value as the revealed card" or "with mana value
/// equal to the revealed card's mana value": one comparison.
/// "from your graveyard or from exile" or "from your graveyard or
/// exile": a list of zones, the preposition said before each or once
/// ([zone-each-from]).
pub fn zone_each_from(o: &mut Out, each: Out, once: Out) {
    alt(o, vec![each, once]);
}

/// "tap and goad X" or "tap X, goad it": two verbs on one object, the
/// object said once or said again as "it" ([tap-and-act]).
pub fn verbs_share_object(o: &mut Out, once: Out, each: Out) {
    alt(o, vec![once, each]);
}

/// "transform" or "convert": one game action, the rules for transforming
/// apply to converting (CR 701.28a; the Transformers rulings: a
/// "whenever it transforms" trigger fires on a convert)
/// ([convert-is-transform]).
pub fn transform(o: &mut Out) {
    alt(o, vec![of("transform"), of("convert")]);
}

/// "a d6" or "a six-sided die": the same die (CR 706.1a: an
/// "N-sided die" or a "dN") ([six-sided-die]).
pub fn six_sided_die(o: &mut Out) {
    alt(o, vec![of("d6"), of("six-sided die")]);
}

/// "your hand or graveyard" or "your hand or your graveyard": one
/// player's zones, the possessive said once or before each
/// ([hand-or-graveyard]).
pub fn possessive_once(o: &mut Out, once: Out, each: Out) {
    alt(o, vec![once, each]);
}

/// "{W}{W}{W} was spent" or "at least three white mana was spent"
/// (adamant): the same mana, three of one color ([adamant]).
pub fn mana_of_one_color(o: &mut Out, symbols: Out, color: &str, n: u32) {
    let words = out(|o| {
        o.w("at least");
        number(o, n);
        o.w(color);
        o.w("mana");
    });
    alt(o, vec![symbols, words]);
}

/// "who controls more lands than you" or "… than you do" (Ward of
/// Bones, Keeper of the Beasts): the same comparison.
pub fn you_do(o: &mut Out) {
    alt(o, vec![of("you do"), of("you")]);
}

pub fn same_stat_as(o: &mut Out, equal_to: Out, same_as: Out) {
    alt(o, vec![equal_to, same_as]);
}

/// "the life your opponents lost this turn" or "the total life lost by
/// your opponents this turn": one amount.
pub fn total_life(o: &mut Out, theirs: Out, total: Out) {
    alt(o, vec![theirs, total]);
}

/// "creatures that entered the battlefield under your control this
/// turn" or "creatures you had enter the battlefield under your control
/// this turn": the same creatures.
pub fn you_had_enter(o: &mut Out, that: Out) {
    alt(
        o,
        vec![
            that,
            of("you had enter the battlefield under your control this turn"),
        ],
    );
}

/// "It's a 1/1 Spirit …" or "Each of them is a 1/1 Spirit …": a
/// reference back said of what was just put onto the battlefield.
/// "They're black Zombies", "They are 5/5 Elemental creatures" (Relive
/// the Past): several objects referred back to ([they-are-in-addition]).
pub fn they_are(o: &mut Out) {
    any_of(o, &["they're", "they are"]);
}

/// One object said in the singular or several in the plural, where the
/// tree holds the objects by reference and so no number: agreement, as
/// `it` is "it" or "them" ([they-are-in-addition]).
pub fn one_or_several(o: &mut Out, one: Out, several: Out) {
    alt(o, vec![one, several]);
}

pub fn it_is_or_each(o: &mut Out) {
    any_of(o, &["it's", "each of them is"]);
}

// ---------------------------------------- agreement and punctuation

/// A number in digits or in words: "3 damage", "three cards". Oracle
/// style picks by what is counted; the number is the same.
pub fn number(o: &mut Out, n: u32) {
    match crate::parse::NUMBERS.get(n as usize) {
        Some(w) => alt(o, vec![of(&n.to_string()), of(w)]),
        None => o.w(&n.to_string()),
    }
}

/// "{E}{E}{E}" or "three {E}": energy counted by its symbols or by a
/// number before one, each symbol one energy counter (CR 107.14).
pub fn energy(o: &mut Out, n: u32) {
    let mut symbols = Out::default();
    for _ in 0..n {
        symbols.tok(Tok::Sym("E".into()));
    }
    let mut counted = Out::default();
    number(&mut counted, n);
    counted.tok(Tok::Sym("E".into()));
    alt(o, vec![symbols, counted]);
}

/// One, said as the article: "draw a card", "add one mana".
pub fn one(o: &mut Out) {
    any_of(o, &["a", "one", "1"]);
}

/// "that many" and "that much": the second for life, damage and mana,
/// which English does not count.
pub fn that_many(o: &mut Out) {
    any_of(o, &["that many", "that much"]);
}

/// "its controller's untap step" or "their controllers' untap steps":
/// each object's own controller's (CR 502.3), said of one object or
/// of each in a set ([doesnt-untap-their-controllers]).
pub fn their_controllers_untap_steps(o: &mut Out, one: Out) {
    let mut each = of("their controllers");
    each.tok(Tok::Possessive);
    each.w("untap steps");
    alt(o, vec![one, each]);
}

/// "that isn't a mana ability", or "that aren't mana abilities" after
/// the plural: the number of the ability noun, not of the object.
pub fn not_mana_ability(o: &mut Out) {
    any_of(
        o,
        &["that isn't a mana ability", "that aren't mana abilities"],
    );
}

/// "that each have a different power" and "with different powers": the
/// singular says of each object what the plural says of the set, that
/// no two share the value.
/// "with a cycling ability", "that has a cycling ability", "with
/// cycling abilities": a relative clause or a "with" phrase saying the
/// object has one, in the number of its noun.
pub fn with_ability(o: &mut Out, kind: Out, n: Num) {
    let form = |lead: &str, noun: &str| {
        let mut f = of(lead);
        f.add(kind.clone());
        f.w(noun);
        f
    };
    let mut forms = vec![form("with a", "ability"), form("that has a", "ability")];
    if n != Num::Sg {
        forms.push(form("with", "abilities"));
        forms.push(form("that have a", "ability"));
    }
    alt(o, forms);
}

/// "an opponent", "one of your opponents": any one player who is your
/// opponent (CR 102.2), said with or without "your".
pub fn an_opponent(o: &mut Out) {
    any_of(o, &["an opponent", "one of your opponents"]);
}

/// Named rewrite [greater-power-or-toughness]: "that creature has
/// greater power or toughness than this creature" (Evolving Adaptive) is
/// "its power is greater than this creature's power or its toughness is
/// greater than this creature's toughness", as Sharp-Eyed Rookie prints
/// it and as evolve's rule says (CR 702.100a).
pub fn greater_power_or_toughness(o: &mut Out, full: Out, short: Out) {
    alt(o, vec![full, short]);
}

/// "one or more opponents", "one or more of your opponents"
/// ([players-dealt-damage]), as `an_opponent` says "your" or not.
pub fn one_or_more_opponents(o: &mut Out) {
    any_of(
        o,
        &["one or more opponents", "one or more of your opponents"],
    );
}

/// "is an Insect creature with base power and toughness 0/1" and "has
/// base power and toughness 9/9": one base size (CR 613.4b), said with
/// "with" after a type and with "has" on its own.
pub fn with_base_pt(o: &mut Out, with: Out, have: Out) {
    alt(o, vec![with, have]);
}

/// "~'s base power becomes …" and "you may have ~'s base power become
/// …": the "may" is the branch's; "have" only words the option.
pub fn have_become(o: &mut Out, said: Out, had: Out) {
    alt(o, vec![said, had]);
}

/// "your life total becomes equal to your starting life total" and "…
/// becomes half your starting life total": the value, with or without
/// "equal to".
pub fn becomes_equal_to(o: &mut Out) {
    alt(o, vec![of("equal to"), Out::default()]);
}

/// "your first creature spell each turn" and "the first creature spell
/// you cast each turn": the spell is the one you cast, said by the
/// possessive or by "you cast", which follows the noun or the rest of
/// the filter ("the first creature spell with flying you cast").
pub fn nth_spell(o: &mut Out, yours: Out, cast_first: Out, cast_last: Out) {
    alt(o, vec![yours, cast_first, cast_last]);
}

/// "a creature card is exiled this way", "… was exiled this way": the
/// tense of a passive said of what this very ability did changes
/// nothing; the verb agrees with its subject.
/// "that was put there", "that were put there": the past of "be"
/// agrees with a noun whose number the tree doesn't hold.
pub fn was_or_were(o: &mut Out) {
    any_of(o, &["was", "were"]);
}

/// "if you spend this mana to cast", "if that mana is spent on", "if
/// that mana is spent to cast": all of the mana, on one spell.
pub fn spend_all(o: &mut Out) {
    any_of(
        o,
        &[
            "if you spend this mana to cast",
            "if that mana is spent on",
            "if that mana is spent to cast",
        ],
    );
}

/// "when you spend this mana", "when that mana is spent".
pub fn when_mana_spent(o: &mut Out) {
    any_of(o, &["you spend this mana", "that mana is spent"]);
}

/// [each-and-each]: "gets +1/+1 for each land you control and +1/+1 for
/// each land card in your graveyard", which Oracle says "… and each land
/// card in your graveyard" (Multani, Yavimaya's Avatar): two bonuses.
pub fn each_and_each(o: &mut Out, spelled: Out, oracle: Out) {
    alt(o, vec![spelled, oracle]);
}

/// Named rewrite [not-marked-this-way]: "the exiled cards not cast
/// this way" (Collected Conjuring) is "the exiled cards that weren't
/// cast this way" (Chaos Wand), the relative clause shortened.
pub fn not_marked_this_way(o: &mut Out, that: Out, not: Out) {
    alt(o, vec![that, not]);
}

/// Named rewrite [not-marked-this-way] (b128): "all cards revealed this
/// way that weren't put onto the battlefield" (Genesis Wave) is "… that
/// weren't put onto the battlefield this way", the "this way" of the "you
/// may put" before left out.
pub fn put_this_way_left_out(o: &mut Out, that: Out, not: Out, left_out: Out) {
    alt(o, vec![that, not, left_out]);
}

/// "a permanent that isn't historic" and "that's not historic"
/// (Desynchronization): one contraction or the other, the same words.
pub fn that_isnt(o: &mut Out) {
    any_of(o, &["that isn't", "that's not"]);
}

/// "can't attack if defending player controls …" and "can't be
/// blocked as long as defending player controls …": a restriction that
/// applies while its condition holds, checked as the restriction is
/// (CR 611.3a, 508.1c, 509.1b) ([defending-player-restriction]).
pub fn while_holds(o: &mut Out) {
    any_of(o, &["if", "as long as"]);
}

/// "both creatures" and "each of those creatures" after "As long as
/// this creature is paired with another creature": soulbond's pair, the
/// same two creatures (CR 702.95b) ([soulbond-pair]).
pub fn paired_pair(o: &mut Out) {
    any_of(o, &["both creatures", "each of those creatures"]);
}

/// "you have a full party" is Oracle's shorthand for four creatures in
/// your party, the most it can hold (CR 700.8) ([full-party]).
pub fn full_party(o: &mut Out, spelled: Out) {
    let oracle = out(|o| o.w("you have a full party"));
    alt(o, vec![spelled, oracle]);
}

/// "it isn't a creature" and "it's not a creature".
pub fn its_not(o: &mut Out, isnt: Out, its_not: Out) {
    alt(o, vec![isnt, its_not]);
}

/// "you may cast Zombie spells by paying {0} rather than paying their
/// mana costs" and "you may pay {0} rather than pay the mana cost for
/// Zombie spells you cast": one alternative cost (CR 118.9).
pub fn rather_than_pay(o: &mut Out, cast: Out, pay: Out) {
    alt(o, vec![cast, pay]);
}

/// "You may exert this creature as it attacks", "exert ~ as he attacks".
pub fn as_it_attacks(o: &mut Out) {
    o.w("as");
    any_of(o, &["it", "he", "she"]);
    o.w("attacks");
}

/// "a creature dealt damage this turn", "target creature that was dealt
/// damage this turn", "opponents who were dealt combat damage this
/// turn": the same filter, with or without the relative clause.
/// [haunted]: "the creature it haunts" on a permanent, "the creature this
/// card haunts" on an instant or sorcery, the same object (CR 702.55b).
pub fn the_creature_it_haunts(o: &mut Out) {
    alt(
        o,
        vec![
            of("the creature it haunts"),
            of("the creature this card haunts"),
        ],
    );
}

/// [for-each-counter-kind]: one more counter of the chosen kind, "put
/// another counter of that kind on X" or "give X another counter of that
/// kind" (Animation Module, Powerful Broker), the same act.
pub fn put_or_give_counter(o: &mut Out, put: Out, give: Out) {
    alt(o, vec![put, give]);
}

/// [static-otherwise]: a static for the negation of the trailing condition
/// of the static before it is said "Otherwise, …" (Gift of Fangs), Oracle's
/// shorthand for "as long as it isn't a Vampire, …".
pub fn static_otherwise(o: &mut Out) {
    o.w("otherwise ,");
}

/// [source-deals-that-damage]: "that damage is dealt to X instead" and
/// "that source deals that damage to X instead" (Jade Monolith) are one
/// redirect: the replaced damage keeps its source (CR 614.9), and the
/// subject is only a reference back to it.
pub fn source_deals_that_damage(o: &mut Out, to: Out) {
    let passive = out(|o| {
        o.w("that damage is dealt to");
        o.add(to.clone());
    });
    let active = out(|o| {
        any_of(o, &["it", "that source", "that spell", "that creature"]);
        any_of(o, &["deals", "deal"]);
        o.w("that damage to");
        o.add(to);
    });
    alt(o, vec![passive, active]);
}

/// [source-deals-that-damage]: "all damage that would be dealt to Y by X
/// is dealt to Z instead" and "if X would deal damage to Y, it deals that
/// damage to Z instead" (Harsh Judgment) are one replacement of the same
/// event (CR 614.1a).
pub fn redirect_said_as_if(o: &mut Out, all: Out, if_would: Out) {
    alt(o, vec![all, if_would]);
}

/// [redirect-this-turn]: "all damage that would be dealt this turn to
/// target creature" (Kor Chant), "… to you this turn by target unblocked
/// creature" (Mirror Strike) and "… to you by unblocked creatures this
/// turn" (Kjeldoran Royal Guard): the duration bounds the whole effect
/// wherever English puts it.
pub fn duration_around_by(o: &mut Out, dur: Out, to: Out, by: Option<Out>) {
    let by = by.unwrap_or_default();
    let seq = |parts: [&Out; 3]| {
        out(|o| {
            for p in parts {
                o.add(p.clone());
            }
        })
    };
    let first = seq([&dur, &to, &by]);
    let middle = seq([&to, &dur, &by]);
    let last = seq([&to, &by, &dur]);
    alt(o, vec![first, middle, last]);
}

/// [dealt-excess-damage]: "X is dealt excess damage" and "excess damage is
/// dealt to X" (Rhino's Rampage) are one event, said either way.
pub fn excess_damage_dealt_to(o: &mut Out, dealt: Out, passive: Out) {
    alt(o, vec![dealt, passive]);
}

pub fn dealt_relative(o: &mut Out, rest: Out) {
    let with = |w: &[&str]| {
        out(|o| {
            any_of(o, w);
            was_or_were(o);
            o.add(rest.clone());
        })
    };
    let that = with(&["that"]);
    let who = with(&["who"]);
    alt(o, vec![rest.clone(), that, who]);
}

pub fn passive_be(o: &mut Out, n: Num) {
    match n {
        Num::Sg => any_of(o, &["is", "was"]),
        Num::Pl => any_of(o, &["are", "were"]),
        Num::Any => any_of(o, &["is", "was", "are", "were"]),
    }
}

/// "this enchantment has no charge counters on it" and "there are no
/// charge counters on this enchantment": one object's counters, said
/// with it as subject or with "there are".
/// Named rewrite [sacrificed-by-controller]: "each player sacrifices
/// all nontoken permanents … they control" and "each nontoken permanent
/// … is sacrificed by its controller": a permanent is sacrificed only by
/// its controller (CR 701.21a), so each says every such permanent's
/// controller sacrifices it, at once.
pub fn sacrificed_by_controller(o: &mut Out, active: Out, passive: Out) {
    alt(o, vec![active, passive]);
}

/// Named rewrite [card-you-exiled]: "the card you exiled" (Flesh) is "the
/// card exiled this way", said where an instruction before it in the same
/// ability exiled one: the controller exiled it, by that instruction.
pub fn card_you_exiled(o: &mut Out, this_way: Out) {
    alt(o, vec![this_way, of("you exiled")]);
}

/// Named rewrite [damage-would-be-dealt]: "damage would be dealt to
/// this creature" is "a source would deal damage to this creature"
/// (CR 120.1: damage is dealt by a source).
pub fn damage_would_be_dealt(o: &mut Out, active: Out, passive: Out) {
    alt(o, vec![active, passive]);
}

/// Named rewrite [prevented-each-point]: "for each 1 damage prevented
/// this way" leads its clause or trails it, once per point either way.
pub fn each_point_prevented(o: &mut Out, lead: Out, trail: Out) {
    alt(o, vec![lead, trail]);
}

/// Named rewrite [shield-rest]: "If damage is prevented this way,
/// ~ deals that much damage to X" is "~ deals damage equal to the
/// damage prevented this way to X", done by the shield each time it
/// prevents damage (CR 615.5), when damage was always prevented.
pub fn damage_prevented_that_much(o: &mut Out, equal: Out, that_much: Out) {
    alt(o, vec![equal, that_much]);
}

pub fn there_are_on(o: &mut Out, has: Out, there: Out) {
    alt(o, vec![has, there]);
}

/// Named rewrite [attached-to-object]: "Equipment attached to ~" is
/// "Equipment that's attached to ~"; English leaves the relative
/// pronoun and its verb out.
pub fn relative_left_out(o: &mut Out, full: Out) {
    alt(o, vec![full, Out::default()]);
}

/// Named rewrite [keyword-cost-its]: "Its flashback cost" is "the
/// flashback cost", the cost of the keyword the sentence before gave.
pub fn keyword_cost(o: &mut Out, keyword: &str) {
    let the = out(|o| {
        o.w("the");
        o.w(keyword);
        o.w("cost");
    });
    let its = out(|o| {
        o.w("its");
        o.w(keyword);
        o.w("cost");
    });
    alt(o, vec![the, its]);
}

/// "it is" and "it's": a pronoun and its verb, contracted or not.
pub fn contraction(o: &mut Out, full: Out, short: Out) {
    alt(o, vec![full, short]);
}

/// "of the chosen quality" and "of that quality": the parity just
/// chosen, by either back-reference.
pub fn chosen_quality(o: &mut Out) {
    any_of(o, &["of the chosen quality", "of that quality"]);
}

pub fn different_values(o: &mut Out, s: Stat) {
    let plural = match s {
        Stat::Power => "powers",
        Stat::Toughness => "toughnesses",
        Stat::ManaValue => "mana values",
        Stat::ManaSymbols(c) => mana_symbols_name(c),
        Stat::Life => "life totals",
    };
    alt(
        o,
        vec![
            of(&format!("that each have a different {}", stat_name(s))),
            of(&format!("with different {plural}")),
        ],
    );
}

/// "that's", "that are"; "it's attacked", "it has attacked"; "there's",
/// "there is": the verb agrees with its subject, or is contracted.
pub fn that_is(o: &mut Out) {
    any_of(o, &["that's", "that are"]);
}

pub fn it_has(o: &mut Out) {
    any_of(o, &["it's", "it has"]);
}

pub fn there_is(o: &mut Out) {
    any_of(o, &["there is", "there's"]);
}

/// The number of a bare noun in a rule about any one of them: "with a
/// counter on it", "with counters on them"; "an ability of",
/// "abilities of"; "a new target", "new targets" (as many as the copied
/// spell has). "With one or more counters" restates "with a counter".
pub fn with_counter(o: &mut Out) {
    any_of(o, &["with a", "with", "with one or more"]);
}

pub fn an_ability_of(o: &mut Out) {
    any_of(o, &["abilities of", "an ability of"]);
}

/// The same with nothing after it: "to activate abilities".
pub fn an_ability(o: &mut Out) {
    any_of(o, &["abilities", "an ability"]);
}

/// "an equip ability" and "equip abilities" (Freya Crescent, Ronin, Shadow
/// Stalker): the mana pays for any one of them, so the number says nothing
/// ([spend-special-uses]).
pub fn an_ability_named(o: &mut Out, keyword: &str) {
    alt(
        o,
        vec![
            of(&format!(
                "{} {keyword} ability",
                if keyword.starts_with(['a', 'e', 'i', 'o', 'u']) {
                    "an"
                } else {
                    "a"
                }
            )),
            of(&format!("{keyword} abilities")),
        ],
    );
}

/// "You may have this creature assign …", "Enchanted creature's
/// controller may have it assign …", "For each creature you control,
/// you may have that creature assign …": the player who assigns a
/// creature's combat damage chooses for it (CR 510.1), so "you" of a
/// creature you control and "its controller" name the same player, and
/// "for each … that creature" says of each what the plural says of all.
pub fn may_have_assign(o: &mut Out, what: Out, each_one: Out) {
    let mut you = Out::default();
    you.w("you may have");
    you.add(what.clone());
    you.w("assign");
    let mut each = Out::default();
    each.w("for each");
    each.add(each_one);
    each.w(",");
    each.w("you may have that creature assign");
    let mut controller = what;
    controller.w("'s controller may have it assign");
    alt(o, vec![you, each, controller]);
}

/// "you may copy it and may choose a new target for the copy", "you
/// may copy it. You may choose new targets for the copy.": the second
/// "may" is the same player's, and the clauses of one ability are
/// followed in order whatever joins them (`joiner`).
pub fn may_copy_new_targets(o: &mut Out, and: Out, sentence: Out) {
    alt(o, vec![and, sentence]);
}

/// "for the copy", "for the copies": agreement with however many
/// copies the effect made, which "copy any number of target spells"
/// or "copy it for each time …" leaves to the game; the choice is made
/// for each copy alike (CR 707.10c). `many` picks the form shown.
pub fn copies(o: &mut Out, many: bool) {
    let (a, b) = if many {
        ("copies", "copy")
    } else {
        ("copy", "copies")
    };
    any_of(o, &[a, b]);
}

pub fn new_targets(o: &mut Out) {
    any_of(o, &["new targets", "a new target"]);
}

/// The conjunction in a list of kinds: "instant and sorcery spells",
/// "instant or sorcery spell", "artifacts and/or enchantments". A filter
/// names every object of any listed kind, so the list is a union
/// whichever word joins it; English picks "and" for plurals. An article
/// may be said again after "or": "a Mountain or a Forest".
pub fn list_conj(o: &mut Out, comma: bool) {
    if comma {
        any_of(o, &[", or", ", and", ", and/or", ", or a"]);
    } else {
        any_of(o, &["or", "and", "and/or", "or a"]);
    }
}

/// The commas of a list ending in "or", or between adjectives that each
/// narrow a noun ("a nonartifact, nonland card"): punctuation.
pub fn or_sep(o: &mut Out, i: usize, len: usize) {
    if i + 1 < len {
        any_of(o, &[",", ", or"]);
    } else {
        any_of(o, &[", or", "or"]);
    }
}

pub fn adj_comma(o: &mut Out) {
    alt(o, vec![Out::default(), of(",")]);
}

/// "{2}, sacrifice a creature", "pay 1 life and exile a blue card": a
/// cost is paid whole (CR 601.2h), so how its parts are listed changes
/// nothing.
pub fn cost_sep(o: &mut Out) {
    any_of(o, &[",", "and", ", and"]);
}

/// "rather than paying its mana cost" (or "their mana costs"), "in
/// addition to paying its other costs" (or without "paying"): which
/// cost a cast's own costs replace or add to.
pub fn paying_tail(o: &mut Out, rather: bool) {
    if rather {
        any_of(
            o,
            &[
                "rather than paying its mana cost",
                "rather than paying their mana costs",
            ],
        );
    } else {
        any_of(
            o,
            &[
                "in addition to paying its other costs",
                "in addition to its other costs",
                "in addition to paying their other costs",
                "in addition to their other costs",
            ],
        );
    }
}

/// Joins two clauses of one ability. A paragraph is one ability (CR
/// 113.2c) and its instructions are followed in the order written (CR
/// 608.2c), so a period, a comma, "and" and "then" between them say the
/// same; the tree keeps the order, which is what they share. After a
/// quoted ability that ended in its own period, the quote ends the
/// sentence and the next clause starts bare.
pub fn joiner(o: &mut Out, after_quote: bool) {
    if after_quote {
        let mut forms: Vec<Out> = JOINERS.iter().map(|s| of(s)).collect();
        forms.push(Out::default());
        alt(o, forms);
        return;
    }
    any_of(o, JOINERS);
}

/// "Coven — Then if you control …, draw a card." on an instant's second
/// paragraph: the paragraphs of an instant or sorcery are its spell
/// abilities (CR 113.3a), followed in the order written (CR 608.2c), so
/// "then" says the order the card's abilities already have, as it does
/// between two clauses of one paragraph (`joiner`). Offered only on a
/// spell's paragraph after its first; `paragraph` checks it.
pub fn then_paragraph(o: &mut Out) {
    alt(o, vec![Out::default(), of("then")]);
}

const JOINERS: &[&str] = &[
    ". ",
    ", then ",
    " and ",
    ", and ",
    ", ",
    " then ",
    ", and then ",
    " and then ",
    ". then ",
];

/// The period after a closing quote whose ability ended with its own
/// (`gains "{T}: Add {C}."`), and a quoted ability's last period before
/// its closing quote mid-sentence (`with "{T}: Add {C}" and loses …`):
/// Oracle style drops one of the two.
pub fn quoted_period(o: &mut Out) {
    alt(o, vec![of("."), Out::default()]);
}

/// A quoted ability's last stop before its closing quote: its period,
/// none (as above), or the comma of the list the quote is an item of,
/// which American punctuation sets inside the quote: `has "Whenever
/// …, draw a card," and is a Rogue`.
pub fn quoted_last_stop(o: &mut Out) {
    alt(o, vec![of("."), Out::default(), of(",")]);
}

/// "to activate abilities of this creature" or "to pay the activation
/// costs of this creature's abilities": activating an ability is
/// paying its costs (CR 602.2b), [spend-mana-of-type].
pub fn activation_costs(o: &mut Out, activate: Out, pay: Out) {
    alt(o, vec![activate, pay]);
}

/// "spend mana as though it were mana of any type" and "mana of any
/// type can be spent": CR 609.4b makes the two one permission.
pub fn any_type_spent(o: &mut Out) {
    any_of(
        o,
        &[
            "spend mana as though it were mana of any type",
            "mana of any type can be spent",
        ],
    );
}

/// "Activate only if … . Activate only as a sorcery." and "Activate
/// only if … and only as a sorcery": two limits on one ability, each
/// its own in the tree, with "activate only" said again or, by English
/// ellipsis, once.
pub fn only_again(o: &mut Out, phrase: Out) {
    let again = out(|o| {
        o.w(". activate only");
        o.add(phrase.clone());
    });
    let and = out(|o| {
        o.w("and only");
        o.add(phrase.clone());
    });
    let comma = out(|o| {
        o.w(", and only");
        o.add(phrase);
    });
    alt(o, vec![again, and, comma]);
}

/// "a creature you control died this turn" and "a creature died under
/// your control this turn": who controlled it as it died (CR 603.10a).
pub fn died_under(o: &mut Out, said: Out, under: Out) {
    alt(o, vec![said, under]);
}

/// "mills half their library" and "mills cards equal to half the number
/// of cards in their library": the same count.
pub fn half_library(o: &mut Out, short: Out, long: Out) {
    alt(o, vec![short, long]);
}

/// "had counters on it", "had a counter on it", "had one or more
/// counters on it": each holds if there was at least one ("one or
/// more" is `AtLeast(N(1))`, SEMANTICS [one-or-more]).
pub fn any_counters(o: &mut Out) {
    any_of(o, &["counters", "a counter", "one or more counters"]);
}

/// "your main phase" and "each of your main phases": a turn has two
/// (CR 505.1), and a step names each one it begins.
pub fn your_main_phase(o: &mut Out) {
    any_of(o, &["your main phase", "each of your main phases"]);
}

/// Named rewrite [each-of-your-postcombat-main-phases]: "each of your
/// postcombat main phases" is "your postcombat main phase", which begins
/// every main phase after the first (CR 505.1a).
pub fn your_postcombat_main_phase(o: &mut Out) {
    any_of(
        o,
        &[
            "your postcombat main phase",
            "each of your postcombat main phases",
        ],
    );
}

/// "a number of +1/+1 counters on it equal to N" and "X +1/+1 counters
/// on it, where X is N": the same count, named or defined.
pub fn where_x(o: &mut Out, a_number: Out, where_x: Out) {
    alt(o, vec![a_number, where_x]);
}

/// "You control your opponents while they're searching their libraries"
/// and "While an opponent is searching their library, you control that
/// player": a plural object whose condition says "they" holds of each
/// one while that one meets it, as "Creatures you control get +1/+1 as
/// long as they're attacking" does of each creature (Opposition Agent's
/// ruling: "While controlling an opponent, you make all choices … for
/// that player").
pub fn each_while_they(o: &mut Out, plural: Out, one: Out) {
    alt(o, vec![plural, one]);
}

/// "the chosen permanents become Treasure artifacts with "…"" (Kitesail
/// Larcenist): a reference holds no number of its own, so what it
/// becomes is said for one or for several, as the verb agrees with
/// either ([reference-number]).
pub fn reference_number(o: &mut Out, one: Out, several: Out) {
    alt(o, vec![one, several]);
}

/// "Look at the top X cards of your library, where X is your devotion
/// to blue. … If X is greater than or equal to …": X defined once holds
/// in every sentence of the ability that says X (CR 107.3i, all
/// instances of X on an object have the same value), so the definition
/// may follow any of them.
pub fn where_x_after(o: &mut Out, forms: Vec<Out>) {
    alt(o, forms);
}

/// "You may spend mana as though it were mana of any type", "mana of any
/// type can be spent" and (named rewrite [any-type-spent], 2nd entry)
/// "you can spend mana of any type" (Vizier of the Menagerie): a
/// permission said to the player who has it, in the passive, or with
/// "can"; CR 609.4b makes them one.
pub fn any_type_permission(o: &mut Out, you_may: Out, passive: Out, you_can: Out) {
    alt(o, vec![you_may, passive, you_can]);
}

/// The separator before item `i` of a list after a quoted ability,
/// whose comma may stand inside the quote instead (`haste, "When …,"
/// and "At …"`): the same list either way.
pub fn quote_list_sep(o: &mut Out, i: usize, len: usize, after_quote: bool) {
    let with = out(|o| list_sep(o, i, len, "and"));
    if !after_quote || i == 0 {
        o.add(with);
        return;
    }
    let without = if i + 1 < len {
        Out::default()
    } else {
        of("and")
    };
    alt(o, vec![with, without]);
}

/// The period after a keyword line: none on a card, one inside a
/// quoted ability or after a cost said in words ("Flashback—Sacrifice
/// three creatures.").
pub fn keyword_period(o: &mut Out) {
    alt(o, vec![Out::default(), of(".")]);
}

/// The mark between two keywords of a line: a comma, or a semicolon
/// where one of them carries reminder text ("Flying; banding (Any
/// creatures with banding …)", Mesa Pegasus), which the reader drops.
pub fn keyword_separator(o: &mut Out) {
    alt(o, vec![of(","), of(";")]);
}

// ---------------------------------------- ellipsis and word order

/// A clause whose subject is the one before it, or "you" for an
/// instruction with none: "Each player discards their hand, then draws
/// seven cards"; "This creature gets +1/+0 and deals 1 damage to you";
/// "Draw a card" is said to the ability's controller, who is "you" (CR
/// 109.5). Saying the subject again changes nothing.
pub fn subject(o: &mut Out, said: Out, verb_alone: Out, verb_after: Out) {
    let mut full = said;
    full.add(verb_after);
    alt(o, vec![verb_alone, full]);
}

/// `subject` with the subject said first: "may" alone reads only after
/// "and", so the first form, the one printed, keeps the player.
pub fn subject_first(o: &mut Out, said: Out, verb_alone: Out, verb_after: Out) {
    let mut full = said;
    full.add(verb_after);
    alt(o, vec![full, verb_alone]);
}

/// One subject with a list of predicates, or each predicate its own
/// sentence with the subject said again: "Equipped creature gets
/// +1/+1 and has flying" holds the same statics as two sentences.
pub fn said_again(o: &mut Out, once: Out, again: Out) {
    alt(o, vec![once, again]);
}

/// "You may put a creature card from your hand onto the battlefield.
/// That creature gains haste." and "…, then have it gain haste": a step
/// after the option is part of it, said in the option's sentence or as
/// a sentence of its own. Either way it happens only if the option was
/// taken, and is no second option.
pub fn option_steps(o: &mut Out, forms: Vec<Out>) {
    alt(o, forms);
}

/// A verb said once for several objects: "put one onto the battlefield
/// and the other into your hand", "destroy target artifact, target
/// creature, and target land", "You and permanents you control gain
/// hexproof". Each object is its own clause in the tree.
/// [cant-be-cast]: "Spells with the chosen name can't be cast" is
/// "players can't cast spells with the chosen name" (Meddling Mage).
pub fn cant_be_cast(o: &mut Out, active: Out, passive: Out) {
    alt(o, vec![active, passive]);
}

/// [you-scry]: "you scry 2" is "scry 2" (Overwhelmed Apprentice, The
/// Scarab God): the imperative is the controller's (CR 701.22a).
pub fn you_scry(o: &mut Out) {
    any_of(o, &["scry", "you scry"]);
}

/// [you-scry] (b128): "you recruit" (The Queen of Dale) is "recruit", any
/// keyword action done by no one else.
pub fn you_act(o: &mut Out, name: &str) {
    let you = format!("you {name}");
    any_of(o, &[name, you.as_str()]);
}

/// [players-skip]: "Players skip their untap steps" (Stasis) is
/// "skip each untap step": each player's is skipped (CR 502).
pub fn players_skip(o: &mut Out, skip: Out) {
    alt(o, vec![skip, of("players skip their untap steps")]);
}

/// [spend-cast-and-activate]: "to cast Elf spells and activate abilities of
/// Elf sources" says the same two uses as "… or activate …".
pub fn spend_cast_and_activate(o: &mut Out) {
    alt(o, vec![out(|o| o.w("or")), out(|o| o.w("and"))]);
}

pub fn gapped(o: &mut Out, with_verb: Out, without: Out) {
    alt(o, vec![with_verb, without]);
}

/// "are the chosen type in addition to their other types", "are the
/// chosen creature type …": the type chosen as the permanent entered,
/// which "choose a creature type" made a creature type either way.
pub fn chosen_type(o: &mut Out) {
    any_of(o, &["the chosen type", "the chosen creature type"]);
}

/// "the first chosen type"; the only one is "the chosen type" or, right
/// after the choice, "that type" ([that-type-is-chosen-type]).
pub fn nth_chosen_type(o: &mut Out, n: Option<Ordinal>) {
    match n {
        None => any_of(o, &["the chosen type", "that type"]),
        Some(Ordinal::First) => o.w("the first chosen type"),
        Some(Ordinal::Second) => o.w("the second chosen type"),
    }
}

/// "you gain half X life and draw half X cards. Round down each time."
/// is "you gain half X life, rounded down, and draw half X cards,
/// rounded down": a rounding said once for every half before it (CR
/// 107.1a, which rounds only where the card says).
pub fn round_each_time(o: &mut Out, each: Out, once: Out) {
    alt(o, vec![each, once]);
}

/// An amount said once for two clauses: "you gain life and draw cards
/// equal to its power" is "you gain life equal to its power and draw
/// cards equal to its power". Each clause holds the amount in the tree.
pub fn shared_amount(o: &mut Out, each: Out, once: Out) {
    alt(o, vec![each, once]);
}

/// "you may play lands and cast spells from your graveyard until end of
/// turn": the zone and duration said once after the last verb hold of
/// each, as `PlayFrom`'s run already says them ([spell-cast-from]).
pub fn zone_said_once(o: &mut Out, again: Out, once: Out) {
    alt(o, vec![again, once]);
}

/// "a noncreature artifact or enchantment" and "a noncreature artifact
/// or noncreature enchantment": the word before the first type belongs
/// to every type after it, said once or again.
/// Named rewrite [limits]: "Activate no more than twice each turn"
/// (Pit Imp, Sewer Rats) is the older wording of "Activate only twice
/// each turn", the same limit.
pub fn activate_only_or_no_more_than(o: &mut Out) {
    any_of(o, &["activate only", "activate no more than"]);
}

/// "once", "twice", "three times".
pub fn times(o: &mut Out, n: u32) {
    match n {
        1 => o.w("once"),
        2 => o.w("twice"),
        n => {
            number(o, n);
            o.w("times");
        }
    }
}

/// Named rewrite [gains-and-becomes]: "gains hexproof and becomes
/// colorless" is "becomes colorless and gains hexproof", one effect whose
/// two parts apply in their own layers (CR 613.1e, 613.1f) whatever order
/// they are said in.
pub fn gains_and_becomes(o: &mut Out, becomes: Out, gains_first: Out) {
    alt(o, vec![becomes, gains_first]);
}

pub fn distributed(o: &mut Out, once: Out, again: Out) {
    alt(o, vec![once, again]);
}

/// Named rewrite [spells-and-spells]: "Kithkin spells and Soldier
/// spells" is "Kithkin and Soldier spells", one set of spells of either
/// group (Ballyrush Banneret's ruling: a spell of both costs {1} less,
/// not {2}). "Artifact tokens and/or creature tokens" (Battle for
/// Bretagard) is the same set, so "and/or" between the groups is one more
/// spelling of it.
pub fn spells_and_spells(o: &mut Out, once: Out, each: Out, each_and_or: Out) {
    alt(o, vec![once, each, each_and_or]);
}

/// A qualifier before or after the clause it qualifies: "If you do,
/// draw a card" and "draw a card if you do"; the order of two
/// predicates of one subject; "return to the battlefield target
/// creature card" and "return target creature card to the battlefield";
/// "the exiled card" and "the card exiled this way"; a token "with
/// "Equipped creature gets +1/+1" and equip {2}", whose keywords and
/// quoted abilities the tree keeps in two lists. English lets them sit
/// either way with the same meaning.
/// [each-ability]: "has each activated ability of X" is "has all
/// activated abilities of X" (The Enigma Jewel).
pub fn each_ability(o: &mut Out, kind: Out) {
    let all = out(|o| {
        o.w("all");
        o.add(kind.clone());
        o.w("abilities of");
    });
    let each = out(|o| {
        o.w("each");
        o.add(kind);
        o.w("ability of");
    });
    alt(o, vec![all, each]);
}

/// Named rewrite [opponents-you-have]: "the number of opponents you
/// have", "for each opponent you have" (Chittering Witch, Rot Hulk) are
/// your opponents, "you have" only saying whose.
pub fn opponents_you_have(o: &mut Out, n: Num) {
    let plain = out(|o| o.noun("opponent", n));
    let had = out(|o| {
        o.noun("opponent", n);
        o.w("you have");
    });
    alt(o, vec![plain, had]);
}

/// Named rewrite [if-you-do-cast-this-way]: "You may cast this card from
/// your graveyard. If you do, it enters with a finality counter on it"
/// (Hundred-Battle Veteran) is "If you cast this card this way, …": the
/// "do" is the cast the permission before it allows.
pub fn if_you_do_cast_this_way(o: &mut Out, full: Out) {
    alt(o, vec![full, of("you do")]);
}

pub fn position(o: &mut Out, before: Out, after: Out) {
    alt(o, vec![before, after]);
}

/// Named rewrite [phase-point-after-first]: "there is an additional
/// combat phase after this phase(,) followed by an additional main phase"
/// (Overpowering Attack, All-Out Assault) is "after this phase, there is
/// an additional combat phase followed by an additional main phase": the
/// point the list goes after, said after its first phase.
pub fn phase_point_after_first(o: &mut Out, before: Out, after: Out, mid: Out, mid_comma: Out) {
    alt(o, vec![before, after, mid, mid_comma]);
}

/// Named rewrite [next-spell-flash]: "The next creature spell you cast this
/// turn can be cast as though it had flash" (Quicken) is "you may cast the
/// next creature spell you cast this turn as though it had flash": only
/// its caster casts it. So is "… can be cast without paying its mana cost"
/// (World War Hulk), "you may cast … without paying its mana cost".
pub fn can_be_cast(o: &mut Out, may: Out, can_be: Out) {
    alt(o, vec![may, can_be]);
}

/// `"…", and equip {0}` and `"…," and equip {0}`: a list's comma after a
/// quoted item, outside its quote or inside it, as American punctuation
/// sets it.
pub fn comma_in_quote(o: &mut Out, outside: Out, inside: Out) {
    alt(o, vec![outside, inside]);
}

/// A token's keywords and quoted abilities, each kind in its own order,
/// the quoted ones said first, last or after some of the keywords
/// ("indestructible, "…," and equip {0}"): one list either way.
pub fn token_list_order(o: &mut Out, keywords_first: Out, abilities_first: Out, between: Vec<Out>) {
    let mut v = vec![keywords_first, abilities_first];
    v.extend(between);
    alt(o, v);
}

/// A step said after the first of a delayed trigger's clauses, the rest
/// its own sentences or joined by "then": "exile it at end of combat,
/// then return it to the battlefield transformed" (Conqueror's
/// Galleon), all done as the step begins.
pub fn position_then(o: &mut Out, before: Out, after: Out, then: Out) {
    alt(o, vec![before, after, then]);
}

/// "a tapped 2/1 … token … that's attacking that opponent" and "a 2/1 …
/// token … that's tapped and attacking that opponent".
pub fn tapped_first(o: &mut Out, lead: Out, late: Out) {
    alt(o, vec![lead, late]);
}

/// The same, and "a tapped and attacking 4/3 … token" (U.S.S. Stargazer)
/// when no player is named ([tokens-attacking-unnamed]).
pub fn tapped_and_attacking_first(o: &mut Out, lead: Out, late: Out, both: Out) {
    alt(o, vec![lead, late, both]);
}

/// "is a black Nightmare" and "is black and is a Nightmare" (Chainer):
/// the same colors and types, the color its own predicate.
pub fn color_predicate(o: &mut Out, joined: Out, split: Out) {
    alt(o, vec![joined, split]);
}

/// Named rewrite [base-size-said-after]: "It's a green Mutant with base
/// power and toughness 3/3" (The Master, Transcendent) is "It's a 3/3
/// green Mutant", the one base size (CR 613.4b) said after what it is.
pub fn base_size_said_after(o: &mut Out, front: Out, after: Out) {
    alt(o, vec![front, after]);
}

/// "Put … onto the battlefield with an additional -1/-1 counter on it"
/// and "Put … onto the battlefield …. Each of them enters with an
/// additional -1/-1 counter on it": the counters are a replacement on
/// the move's entering either way (CR 614.1c), said with the move or
/// in the sentence after it.
pub fn enters_with_after(o: &mut Out, with: Out, after: Out) {
    alt(o, vec![with, after]);
}

/// "If you control a creature with power 4 or greater, instead search
/// …" and "… search … instead": "instead" before or after the clauses
/// it replaces with, or unsaid where they say "instead of" themselves.
pub fn instead(o: &mut Out, forms: Vec<Out>) {
    alt(o, forms);
}

/// Named rewrite [for-each-is-the-amount]: "you gain 1 life for each
/// creature you control" and "you gain life equal to the number of
/// creatures you control" are one life gain of that many (the Ajani's
/// Pridemate ruling; CR 701.9b), as are a creation, counters, a life
/// loss, damage, a mill and a discard "for each".
pub fn for_each_is_the_amount(o: &mut Out, counted: Out, per_each: Out) {
    alt(o, vec![counted, per_each]);
}

/// "the controller of that creature" and "that creature's controller":
/// the two English genitives.
pub fn genitive(o: &mut Out, of_form: Out, s_form: Out) {
    alt(o, vec![of_form, s_form]);
}

/// "an exiled card", "a card in exile": an adjective or a phrase.
pub fn exiled(o: &mut Out, adjective: Out, phrase: Out) {
    alt(o, vec![adjective, phrase]);
}

/// The preposition before the battlefield follows the verb, and English
/// puts things "on" it:
/// "exile all creatures … from the battlefield", "each creature on the
/// battlefield".
pub fn on_from(o: &mut Out) {
    any_of(o, &["on", "from"]);
}

/// "2 plus the sacrificed creature's mana value": a sum is the same in
/// either order.
pub fn sum(o: &mut Out, a: Out, b: Out) {
    let mut ab = a.clone();
    ab.w("plus");
    ab.add(b.clone());
    let mut ba = b;
    ba.w("plus");
    ba.add(a);
    alt(o, vec![ab, ba]);
}

/// "unless it has the same name as …": "unless" is "if not". "You
/// control no Demons", "you don't control a Demon": none of them is not
/// one of them.
pub fn unless(o: &mut Out, if_not: Out, unless: Out) {
    alt(o, vec![if_not, unless]);
}

/// Named rewrite [cant-cast-unless]: "You can't cast this spell unless
/// there are seven or more cards in your graveyard" (Proft, Sinister
/// Mastermind) is "cast this spell only if …": a spell can be cast only
/// if no rule or effect prohibits it (CR 601.3), and "unless" is "if not".
/// "You can't cast ~ if you've played a land this turn" (Rock Jockey) and
/// "You can't cast ~ during your first, second, or third turns of the game"
/// (Jace Reawakened) say "only if not c" by naming c.
pub fn cant_cast_unless(o: &mut Out, only: Out, cond: Out, negated: Option<CantCastWhen>) {
    let mut unless = of("you can't cast");
    this_card(&mut unless, of("this spell"));
    unless.w("unless");
    unless.add(cond);
    let mut v = vec![only, unless];
    if let Some(n) = negated {
        let mut when = of("you can't cast");
        this_card(&mut when, of("this spell"));
        match n {
            CantCastWhen::If(c) => {
                when.w("if");
                when.add(c);
            }
            CantCastWhen::During(d) => when.add(d),
        }
        v.push(when);
    }
    alt(o, v);
}

/// What a "you can't cast this spell …" names when it is "only if not c".
pub enum CantCastWhen {
    If(Out),
    During(Out),
}

/// "you have at least 10 life more than your starting life total" and
/// "your life total is at least 10 greater than your starting life
/// total" (Elenda, Saint of Dusk): one comparison of a life total with
/// the starting one (CR 119.1), said of the player or of the total.
pub fn life_more_than_starting(o: &mut Out, k: u32) {
    let mut have = of("you have at least");
    number(&mut have, k);
    have.w("life more than your starting life total");
    let mut total = of("your life total is at least");
    number(&mut total, k);
    total.w("greater than your starting life total");
    alt(o, vec![have, total]);
}

pub fn control_no(o: &mut Out, no: Out, dont: Out) {
    alt(o, vec![no, dont]);
}

/// "this artifact has three or more brick counters on it", "there are
/// three or more brick counters on this artifact": one count, said of
/// the object or of the counters.
pub fn counters_on(o: &mut Out, has: Out, there_are: Out) {
    alt(o, vec![has, there_are]);
}

/// "any of the exiled card's colors" and "any color among legendary
/// creatures you control": both pick from the union of the colors those
/// objects have.
pub fn colors_of(o: &mut Out, possessive: Out, among: Out) {
    alt(o, vec![possessive, among]);
}

// ---------------------------------------- back-references

/// "it", "them", "they"; "that", "those", "the"; "its", "their":
/// a pronoun or a definite article agrees with the noun it points back
/// to, which the tree holds by position, not by word. A character card
/// is "he" or "she", "him" or "her", where another object is "it".
/// "during your turn", "as long as it's your turn" (Faithful
/// Pikemaster): one static condition, said either way
/// ([during-your-turn]).
pub fn during_your_turn(o: &mut Out) {
    any_of(o, &["during your turn", "as long as it's your turn"]);
}

pub fn it(o: &mut Out) {
    any_of(o, &["it", "them", "they", "him", "her", "he", "she"]);
}

pub fn that(o: &mut Out) {
    any_of(o, &["that", "those", "the"]);
}

/// "that creature's controller sacrifices it": an object said a second
/// time in one clause is said by pronoun, English naming a noun once
/// per clause. The tree holds both as the same object, so the pronoun
/// can be nothing else (Animate Dead's delayed trigger).
pub fn again_it(o: &mut Out, named: Out) {
    alt(o, vec![of("it"), of("them"), named]);
}

/// The card itself: "this card", "this creature", "this Aura", "this
/// spell", "~". "This [descriptor]" refers to that one object even if
/// it isn't the appropriate quality at the time (CR 700.7): Oblivion
/// Ring's "When this enchantment leaves the battlefield" would still be
/// the card if it had stopped being an enchantment, and Animate Dead's
/// "attach this Aura to it" the card if it were no Aura. So Oracle's
/// noun is shorthand for "this card", and the tree holds none. The
/// noun is any card type, supertype or subtype, or "card", "spell",
/// "token", "permanent" (`vocab::is_self_descriptor`); this entry is
/// only built where the tree has `Quant::SelfRef`. A character card is
/// "he" or "she" in its own text, and Oracle text gives a gendered
/// pronoun to nothing else. Referred back to, it is `pronoun`.
pub fn this_card(o: &mut Out, pronoun: Out) {
    let mut this = of("this");
    this.0.push(Piece::Descriptor);
    let mut forms = vec![this];
    forms.extend(["~", "he", "she", "him", "her"].map(of));
    forms.push(pronoun);
    alt(o, forms);
}

/// "this ability", and "it" for it said again in its own sentence
/// ("This ability costs {1} less to activate if it targets …"): the
/// ability the text is part of (CR 113.1).
pub fn this_ability(o: &mut Out) {
    any_of(o, &["this ability", "it"]);
}

/// "cards exiled with it", "cards exiled with ~": "it" there is the
/// object whose ability exiled them, the card itself (CR 607.2a).
pub fn exiled_with_it(o: &mut Out, named: Out) {
    alt(o, vec![named, of("it")]);
}

/// "becomes an artifact creature" and "… in addition to its other
/// types": an object that becomes an artifact creature keeps its prior
/// card types and subtypes either way (CR 205.1b); "becomes an Island"
/// keeps all but its land types with nothing said (CR 205.1a).
pub fn keeps_implied(o: &mut Out, said: Out) {
    alt(o, vec![Out::default(), said]);
}

/// "Destroy the creature with the least power. If two or more creatures
/// are tied for least power, you choose one of them." (Porphyry Nodes):
/// the effect's controller makes its choices (CR 608.2d), so the
/// sentence says nothing the one object doesn't ([tied-you-choose]).
pub fn tied_you_choose(o: &mut Out, said: Out) {
    alt(o, vec![Out::default(), said]);
}

/// "when each opponent casts their first spell of the game, …" and "for
/// each opponent, when that player casts …": "each" said inside the
/// event or before it, one delayed trigger per opponent either way.
pub fn each_in_trigger(o: &mut Out, per: Out, inside: Out) {
    alt(o, vec![per, inside]);
}

/// "Tyvar gains indestructible until end of turn. Tap it." and "… Tap
/// Tyvar.": after a sentence whose only object is the card, "it" can
/// name nothing else.
pub fn it_self(o: &mut Out, named: Out, it: Out) {
    alt(o, vec![named, it]);
}

/// "When this creature dies, return it to its owner's hand", "~ has
/// hexproof as long as it entered this turn": the card itself, said by
/// its name or by a pronoun where the text refers back to it. The tree
/// holds which object the pronoun is (SEMANTICS [referent-trigger]); which
/// word says it is English.
pub fn the_card(o: &mut Out, named: Out, pronoun: Out) {
    alt(o, vec![named, pronoun]);
}

/// "deals 1 damage to that player", "… to them": the singular "they"
/// of a player, in the object case. Plural objects are "each of them".
pub fn them(o: &mut Out) {
    any_of(
        o,
        &["that player", "them", "the player", "they", "that opponent"],
    );
}

/// Named rewrite [look-at-and-play]: "You may look at and play those
/// cards for as long as they remain exiled" (Outrageous Robbery) is "You
/// may look at those cards for as long as they remain exiled and play
/// them for as long as they remain exiled": two permissions, one verb
/// phrase for both.
pub fn look_at_and_play(o: &mut Out, apart: Out, joined: Out) {
    alt(o, vec![apart, joined]);
}

/// Named rewrite [spent-this-way]: "Mana of any type can be spent to
/// cast a spell this way" (Gonti, Night Minister) is "If you cast a
/// spell this way, mana of any type can be spent to cast it" (Bloodsoaked
/// Insight): the same rule for a spell the permission casts (CR 609.4b).
pub fn spent_this_way(o: &mut Out, iff: Out, passive: Out) {
    alt(o, vec![iff, passive]);
}

/// Named rewrite [they-continues]: "that creature's controller may play
/// that card and they may spend mana …" (Curse of Hospitality) is "…
/// and that creature's controller may spend mana …": "they" names the
/// player the clause before named, as the tree says it again.
pub fn they_continues(o: &mut Out, named: Out, they: Out) {
    alt(o, vec![named, they]);
}

/// Named rewrite [cant-block-with]: "your opponents can't block with
/// creatures with even mana values" (Void Winnower) is "creatures with
/// even mana values your opponents control can't block": a player
/// blocks (CR 509.1a) and attacks (CR 508.1a) only with creatures they
/// control.
pub fn block_with(o: &mut Out, held: Out, by: Out) {
    alt(o, vec![held, by]);
}

/// Named rewrite [rather-than-paying]: "rather than paying its mana
/// cost" (Nashi, Moon Sage's Scion) is "rather than pay its mana cost"
/// (Inside Information): the same alternative cost (CR 118.9).
pub fn rather_than_paying(o: &mut Out) {
    any_of(
        o,
        &[
            "rather than pay its mana cost",
            "rather than paying its mana cost",
        ],
    );
}

/// Named rewrite [enchanted-opponent]: "at the beginning of enchanted
/// opponent's end step" (Tenuous Truce) is the enchanted player's: an
/// Aura with "Enchant opponent" can enchant no other player (CR 702.5a).
pub fn enchanted_players(o: &mut Out) {
    alt(
        o,
        vec![of("enchanted player's"), of("enchanted opponent's")],
    );
}

/// Named rewrite [that-opponent]: "if that opponent has more life than
/// another of your opponents" (Breena, the Demagogue) is "that player",
/// the opponent the trigger saw attacked.
pub fn that_opponent(o: &mut Out) {
    alt(o, vec![of("that player"), of("that opponent")]);
}

/// Named rewrite [keyword-cost-paid]: "its prowl cost", "this spell's
/// surge cost", "his sneak cost" -> "this card's prowl cost": the cost
/// this card was cast for, whatever the text calls the card (CR 700.7's
/// "this [something]" reading, the 2026-10-13 SelfRef ruling).
pub fn this_cards(o: &mut Out) {
    any_of(
        o,
        &[
            "this card's",
            "its",
            "her",
            "his",
            "this spell's",
            "this creature's",
        ],
    );
}

pub fn its(o: &mut Out) {
    any_of(o, &["its", "their", "his", "her"]);
}

/// "put its counters on", "put those counters on": every counter on an
/// object referred back to. The parser reads "those counters" so only
/// after an intervening "if it had counters on it" (The Ozolith), where
/// "those" points back to the counters that clause said were on it; the
/// determiner changes which noun the reference goes through, not which
/// counters are put.
pub fn its_counters(o: &mut Out) {
    any_of(o, &["its", "their", "his", "her", "those"]);
}

/// Named rewrite [remove-those-counters]: "Then if there are three or more
/// ribbon counters on this creature, remove those counters" (Prize Pig) is
/// "… remove all ribbon counters from this creature": "those" points back
/// to the counters the condition counted, which are all of that kind on
/// it. "remove them" (Heirloom Mirror) and "remove them all" (Strixhaven
/// Stadium) after "if it has N or more <kind> counters on it" say the
/// same, as does "remove all of them [from it]" (Lightning Coils,
/// Replicating Ring, Sarulf). The parser reads these only right after that
/// condition.
pub fn remove_those_counters(o: &mut Out, spelled: Out) {
    alt(
        o,
        vec![
            spelled,
            of("remove all of them from it"),
            of("remove all of them"),
            of("remove those counters"),
            of("remove them all"),
            of("remove them"),
        ],
    );
}

/// The same of this card: "this card's counters", or "those counters"
/// after "if it had counters on it" (Scolding Administrator, Iron
/// Apprentice), where "it" is this card ([put-those-counters]).
pub fn self_counters(o: &mut Out, named: Out) {
    alt(o, vec![named, out(its_counters)]);
}

/// "it's", "the copy is", "they're" (or "it isn't", "the copy isn't",
/// "they're not"): the copy or copies a copy effect's exception is said
/// of, by pronoun or noun.
/// Named rewrite [copy-also-is-again]: "except it isn't legendary and is a
/// Mutant in addition to its other types" (The Cloning of Shredder) ->
/// "… and it's a Mutant …": after an earlier exception, the copy is said
/// once for both.
pub fn copy_is_again(o: &mut Out) {
    let full = out(|o| copy_is(o, false));
    alt(o, vec![full, of("is"), of("are")]);
}

pub fn copy_is(o: &mut Out, neg: bool) {
    let forms: &[&str] = if neg {
        &[
            "it isn't",
            "it's not",
            "it is not",
            "that token isn't",
            "the token isn't",
            "the token is not",
            "the copy isn't",
            "the copy is not",
            "they're not",
            "they aren't",
            "the tokens aren't",
            "those tokens aren't",
            "those creatures aren't",
            "the copies aren't",
        ]
    } else {
        &[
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
        ]
    };
    any_of(o, forms);
}

/// "you may have it become …" after a may, or the plain "it becomes"
/// where the clause is not the may's own.
pub fn have_or_not(o: &mut Out, have: Out, plain: Out) {
    alt(o, vec![have, plain]);
}

pub fn it_is(o: &mut Out) {
    any_of(o, &["it's", "he's", "she's"]);
}

/// "it", "that ability", "the token": the same back-reference, said by
/// pronoun or by noun. Likewise "from among them" and "from among those
/// cards", "if it was kicked" and "if this spell was kicked", and "It
/// can't be regenerated" and "A creature destroyed this way can't be
/// regenerated".
pub fn anaphor(o: &mut Out, noun: &str) {
    alt(
        o,
        vec![
            of("it"),
            of(&format!("that {noun}")),
            of(&format!("the {noun}")),
        ],
    );
}

/// Named rewrite [among-them] for the third: "puts all permanent cards
/// among them onto the battlefield" (Pyxis of Pandemonium) is "from among
/// them", the cards just named.
/// "one or more of them" says the pool as "from among them" does:
/// a pointer to it holds no preposition ([backref]).
pub fn from_among_them(o: &mut Out) {
    any_of(
        o,
        &[
            "from among them",
            "from among those cards",
            "among them",
            "of them",
        ],
    );
}

/// "Put both cards onto the battlefield", "put those cards …": two
/// objects a pointer names, whichever word the text gives them.
pub fn both_or_those(o: &mut Out, both: Out, those: Out) {
    alt(o, vec![both, those]);
}

/// "this spell was kicked", "this creature was kicked": the card by any
/// descriptor, as `this_card` says it.
/// [bargained]: "<this spell> was bargained", or "it's bargained" as a
/// cost static says it while the spell is cast.
pub fn bargained(o: &mut Out) {
    let mut was = Out::default();
    cast_self(&mut was);
    was.w("was bargained");
    alt(o, vec![was, of("it's bargained")]);
}

/// The card as the spell it was cast as: "this spell", "this
/// <descriptor>", "it", "~" in "… was kicked", "… was bargained".
pub fn cast_self(o: &mut Out) {
    let mut this = of("this");
    this.0.push(Piece::Descriptor);
    // "if he was kicked" (Josu Vess, Lich Knight) names the card too.
    alt(
        o,
        vec![
            of("this spell"),
            this,
            of("it"),
            of("~"),
            of("he"),
            of("she"),
        ],
    );
}

/// "It can't be regenerated", "The creature can't be regenerated",
/// "Creatures destroyed this way can't be regenerated": what the destroy
/// before named, by pronoun, by a definite noun of a type it was said
/// to have, or as what it destroyed. Every destroyed object is a
/// permanent (CR 701.8a), so that noun is always licensed.
pub fn destroyed(o: &mut Out, types: &[String]) {
    let mut forms = vec![of("it"), of("they")];
    for t in types.iter().map(String::as_str).chain(["permanent"]) {
        let pl = plural(t);
        for f in [
            format!("that {t}"),
            format!("the {t}"),
            format!("those {pl}"),
            format!("a {t} destroyed this way"),
            format!("{pl} destroyed this way"),
        ] {
            forms.push(of(&f));
        }
    }
    alt(o, forms);
}

/// "Destroy that creature. It can't be regenerated.", "destroy target
/// Knight and it can't be regenerated": a second sentence or a second
/// clause of one subject, the same instruction ([no-regen-after]).
pub fn regen_join(o: &mut Out) {
    let mut stop = Out::default();
    stop.tok(Tok::Period);
    alt(o, vec![stop, of("and")]);
}

/// Named rewrite [first-time-during-each]: "for the first time during
/// each of your turns" (Cat Collector) is "for the first time each turn
/// during your turn", the turn's first such event on a turn that is yours.
pub fn first_time_during_each(o: &mut Out, yours: bool) {
    let whose = if yours { "your" } else { "their" };
    alt(
        o,
        vec![
            of(&format!("for the first time each turn during {whose} turn")),
            of(&format!("for the first time during each of {whose} turns")),
        ],
    );
}

/// Named rewrite [counters-on-group]: "the number of counters among
/// creatures you control" (Maester Seymour) is the counters on each of
/// them, summed, "the number of counters on creatures you control".
pub fn counters_among(o: &mut Out) {
    any_of(o, &["on", "among"]);
}

/// "~ deals 5 damage to target creature. The damage can't be prevented.",
/// "instead ~ deals 5 damage to that permanent or player and the damage
/// can't be prevented": a second sentence or a second clause, the same
/// instruction about the one damage ([damage-cant-be-prevented]).
pub fn damage_unpreventable(o: &mut Out) {
    regen_join(o);
    o.w("the damage can't be prevented");
}

/// "Destroy target creature if it's white. A creature destroyed this way
/// can't be regenerated.", "… where X is …. They can't be regenerated.":
/// the sentence said after the condition or definition that holds the
/// destroy, rather than right after the destroy, names the same
/// destroyed objects ([no-regen-after]).
pub fn regen_after_branch(o: &mut Out, inside: Out, after: Out) {
    alt(o, vec![inside, after]);
}

/// "twice that many of each of those kinds of counters", "… of those
/// counters": the counters an event named, kind by kind either way.
pub fn those_counters(o: &mut Out) {
    any_of(
        o,
        &[
            "each of those kinds of counters",
            "those counters",
            "that counter",
        ],
    );
}

/// "that player", "they", "the player"; "their", "that player's": the
/// player an earlier clause named. The verb agrees with the form.
pub fn that_player(o: &mut Out) {
    any_of(
        o,
        &[
            "that player",
            "they",
            "the player",
            "those players",
            "that opponent",
            // Named rewrite [first-player-chose] (Oath of Druids).
            "the first player",
        ],
    );
}

/// Named rewrite [that-library]: "put the rest on the bottom of that
/// library in a random order" (Gonti, Lord of Luxury) is the library
/// the sentence named, "target opponent's", whose owner a later "their"
/// names: `Player::That`.
pub fn that_library(o: &mut Out) {
    alt(
        o,
        vec![
            of("their library"),
            of("that player's library"),
            of("that opponent's library"),
            of("that library"),
        ],
    );
}

pub fn their(o: &mut Out) {
    alt(
        o,
        // "the player's" as `that_player` takes "the player": "don't
        // untap during the player's next untap step" (Pollen Lullaby).
        vec![
            of("their"),
            of("that player's"),
            of("that opponent's"),
            of("the player's"),
        ],
    );
}

/// "they've cast this turn", "that player has cast this turn": the
/// player by pronoun or by name, the verb contracted or not.
pub fn they_have(o: &mut Out) {
    any_of(o, &["they've", "they have", "that player has"]);
}

/// "spells they cast this turn", "spells that player casts this
/// turn": the player by pronoun or by name, the verb agreeing.
pub fn they_cast(o: &mut Out) {
    any_of(o, &["they cast", "that player casts"]);
}

/// "if that player does", "if the player does": the player an earlier
/// clause offered a choice, by its name or by anaphor.
pub fn anaphor_player(o: &mut Out, said: Out, pronoun: Out) {
    alt(o, vec![said, pronoun]);
}

/// "the rest", "the other", "the others", "the other cards": what an
/// earlier choice left, in the number it has.
pub fn the_rest(o: &mut Out) {
    any_of(
        o,
        &[
            "the rest",
            "the other",
            "the others",
            "the rest of the cards",
            "the rest of those cards",
            "the other cards",
        ],
    );
}

/// "cards in hand", "cards in your hand": the subject's own hand, said
/// or not.
pub fn own(o: &mut Out, who: &Player) {
    let whose = if *who == Player::You { "your" } else { "their" };
    alt(o, vec![Out::default(), of(whose)]);
}

// ---------------------------------------- words read the same either way

/// "If you don't put the card onto the battlefield" and "If you don't
/// put a card into your hand this way": the put asked about is the one
/// the same ability offered, said or not.
pub fn this_way_or_not(o: &mut Out) {
    alt(o, vec![Out::default(), of("this way")]);
}

/// "a … token named Wirefly with flying", "a … token with flying named
/// Wirefly" and "a … token named Spark Elemental. It has trample": one
/// token, its name said before or after what it has, or what it has said
/// as a sentence of its own ([token-has-quoted]).
pub fn named_after(o: &mut Out, before: Out, after: Out, it_has: Out) {
    alt(o, vec![before, after, it_has]);
}

/// "in their mana costs" and "in their mana cost": each object has
/// one mana cost, said in the plural or not.
pub fn cost_or_costs(o: &mut Out, agreeing: Out) {
    alt(o, vec![agreeing, of("cost")]);
}

/// "if you didn't cast it this way" and "If you don't cast it": the
/// cast the same ability offered, not done.
/// Named rewrite [didnt-option]: "You may cast it … if it's an instant
/// spell …. If you don't, put that card into your hand" (Discover the
/// Impossible) is "If you don't cast it": the option the sentence before
/// offered, said by its verb or not.
/// Named rewrite [x-turned-face-up]: a face-up trigger's X is the X
/// paid to turn the card face up (Bane of the Living), said or not.
pub fn x_turned_face_up(o: &mut Out, said: Out, bare: Out) {
    alt(o, vec![said, bare]);
}

/// "with {X} in its mana cost" and "with a mana cost that contains {X}"
/// (Unbound Flourishing).
pub fn cost_contains_x(o: &mut Out, in_cost: Out) {
    alt(o, vec![in_cost, of("with a mana cost that contains {X}")]);
}

/// "that died under your control this turn" and "you controlled that
/// died this turn" (Tobias, Doomed Conqueror).
pub fn you_controlled_died(o: &mut Out, under: Out, controlled: Out) {
    alt(o, vec![under, controlled]);
}

/// "creatures destroyed this way" and "creatures you controlled that were
/// destroyed this way" (Kaya's Wrath): the same mark, with or without
/// the relative clause.
pub fn that_was(o: &mut Out) {
    alt(o, vec![Out::default(), of("that was"), of("that were")]);
}

pub fn dont_alone(full: Out) -> Out {
    let mut o = Out::default();
    alt(&mut o, vec![full, of("you don't")]);
    o
}

pub fn didnt_cast(o: &mut Out, didnt: Out, dont: Out) {
    alt(o, vec![didnt, dont]);
}

/// "can't have flying" and "can't have or gain flying": an object that
/// can't have an ability can't gain it, so "or gain" only says so.
pub fn or_gain(o: &mut Out) {
    alt(o, vec![Out::default(), of("or gain")]);
}

/// "each of those creatures", "each of up to two target creatures";
/// "each with power greater than …": "each" says distributively what a
/// rule about the objects says of each of them anyway.
/// Named rewrite [attacking-player]: "creatures attacking you" ->
/// "creatures that are attacking you", English's reduced relative
/// clause, with no rules meaning of its own (Boarded Window).
pub fn that_is_attacking(o: &mut Out, long: Out, short: Out) {
    alt(o, vec![long, short]);
}

/// Named rewrite [blocking-object]: "creatures blocking it" ->
/// "creatures that are blocking it", the same reduced relative clause
/// (Rabid Elephant, Arc Spitter).
pub fn that_is_blocking(o: &mut Out, long: Out, short: Out) {
    alt(o, vec![long, short]);
}

/// Named rewrite [second-target]: "a second target" -> "another
/// target", said after a first target. Daghatar the Adamant's ruling:
/// "The two targets of the last ability must be different creatures."
pub fn another_target_after_one(o: &mut Out) {
    alt(o, vec![of("another target"), of("a second target")]);
}

pub fn each_of(o: &mut Out) {
    alt(o, vec![Out::default(), of("each of")]);
}

/// "that damage", or "the damage dealt" said bare in an ability whose
/// trigger dealt it (Primo's "equal to the damage dealt"), or "the amount
/// of damage dealt" (Kotis, [that-damage-amount-of]).
pub fn that_damage(o: &mut Out) {
    any_of(
        o,
        &[
            "that damage",
            "the damage dealt",
            "the amount of damage dealt",
        ],
    );
}

/// "creatures that are enchanted by …", "each creature that's enchanted
/// by …", "creatures enchanted by …": one relative clause.
pub fn enchanted_by(o: &mut Out) {
    any_of(
        o,
        &[
            "enchanted by",
            "that's enchanted by",
            "that are enchanted by",
        ],
    );
}

/// [excess-damage]: "the excess damage dealt this way", "the amount of
/// excess damage dealt this way" (Windswift Slice): one amount, "the
/// amount of" saying nothing more. Named rewrite [excess-damage]:
/// "that excess damage" after "If excess damage was dealt this way"
/// (Contest of Claws) -> "the excess damage dealt this way".
pub fn excess_damage(o: &mut Out, dealt: Out, after_condition: bool) {
    let mut forms = vec![
        out(|o| {
            o.w("the");
            o.add(dealt.clone());
        }),
        out(|o| {
            o.w("the amount of");
            o.add(dealt);
        }),
    ];
    if after_condition {
        forms.push(of("that excess damage"));
    }
    alt(o, forms);
}

/// Named rewrite [with-its-stat]: "permanents with that spell's mana
/// value" (Celestial Kirin) -> "with mana value equal to that spell's
/// mana value".
pub fn with_its_stat(o: &mut Out, spelled: Out, short: Out) {
    alt(o, vec![spelled, short]);
}

/// Named rewrite [owner-shuffles-it]: "that creature's owner shuffles
/// it into their library" (Weeping Angel) -> "… shuffles that creature
/// …": the object the owner was named by, said again by pronoun.
pub fn owner_shuffles_it(o: &mut Out, spelled: Out) {
    alt(o, vec![spelled, of("it")]);
}

/// Named rewrite [return-both]: "Return target creature and target land to
/// their owners' hands" (Churning Eddy) -> one move of each object to that
/// place: one verb and one destination said for both.
pub fn return_both(o: &mut Out, apart: Out, once: Out) {
    alt(o, vec![apart, once]);
}

/// Named rewrite [put-one-of-each]: "put a creature card and/or a land
/// card from among them into your hand" (Kiora, Master of the Depths)
/// -> one move of up to one card of each kind, each with the zone said
/// again: "and/or" lets either card, both or neither be put.
pub fn put_one_of_each(o: &mut Out, apart: Out, once: Out) {
    alt(o, vec![apart, once]);
}

/// Named rewrite [cast-either-target]: "You may cast up to one target
/// instant card and/or up to one target sorcery card from your
/// graveyard each with mana value X or less without paying their mana
/// costs" (Finale of Promise) -> one option per target, each with the
/// zone and mana value said again. Its ruling: "you cast the target
/// instant card and/or the target sorcery card in either order".
pub fn cast_either_target(o: &mut Out, apart: Out, once: Out) {
    alt(o, vec![apart, once]);
}

/// Named rewrite [those-spells-cast]: "each of those spells" said
/// after "a spell cast this way" (Finale of Promise) -> "each spell
/// cast this way", the spells the ability cast.
pub fn those_spells_cast(o: &mut Out, spelled: Out) {
    alt(o, vec![spelled, of("each of those spells")]);
}

pub fn each_with(o: &mut Out) {
    any_of(o, &["with", "each with"]);
}

/// "permanents you control also gain indestructible": "also" says the
/// effect adds to the one before it, which a later effect does anyway.
pub fn also(o: &mut Out) {
    alt(o, vec![Out::default(), of("also")]);
}

/// "One or two target creatures each get +2/+2": "each" after a plural
/// subject says distributively what a bonus to the objects gives each
/// of them anyway, as "each of" before it does.
pub fn each_after(o: &mut Out) {
    alt(o, vec![Out::default(), of("each")]);
}

/// "with the same name as one another": the objects are compared with
/// one another. "Whichever comes first": an "until A or B" ends at the
/// first. "Shares at least one creature type": "shares a creature type".
pub fn same_name(o: &mut Out) {
    any_of(
        o,
        &["with the same name", "with the same name as one another"],
    );
}

/// "a card with the same name is in a graveyard" and "… with the same
/// name as it": one object has no "one another", so the name it shares
/// is the one named before, said or not.
pub fn same_name_as_it(o: &mut Out, said: Out) {
    alt(o, vec![of("with the same name"), said]);
}

/// "becomes a 4/4 artifact creature with flying" and "… and gains
/// flying": the abilities one effect adds, in layer 6 either way (CR
/// 613.1f, 613.6), for the same duration.
pub fn becomes_with(o: &mut Out, with: Out, and_gains: Out) {
    alt(o, vec![with, and_gains]);
}

/// Named rewrite [gains-after-keeps]: "becomes a Dragon in addition to
/// his other types and gains flying" (Sarkhan, Dragon Ascendant) says
/// the same keywords after what the becomes keeps.
pub fn gains_after_keeps(o: &mut Out, before: Out, after: Out) {
    alt(o, vec![before, after]);
}

/// "+1: Add {R}." on a planeswalker and "[+1]: Add {R}." inside a
/// quoted ability: Oracle text brackets a loyalty cost inside quotes,
/// the same cost (CR 107.7 writes the loyalty symbol "[+N]").
pub fn loyalty_cost(o: &mut Out, plain: Out, bracketed: Out) {
    alt(o, vec![plain, bracketed]);
}

pub fn whichever_first(o: &mut Out) {
    alt(o, vec![Out::default(), of(", whichever comes first")]);
}

pub fn shares_a(o: &mut Out) {
    any_of(o, &["a", "at least one"]);
}

/// "10 or more", "4 or greater": both are "at least".
pub fn or_more(o: &mut Out) {
    any_of(o, &["or greater", "or more"]);
}

/// "five or more other Mountains", "at least five other Mountains": the
/// same lower bound, said after the number or before it.
pub fn at_least(o: &mut Out, or_more: Out, at_least: Out) {
    alt(o, vec![or_more, at_least]);
}

/// Named rewrite [self-and-another]: "~ and at least one other
/// creature attack" (Arthur, Marigold Knight) is "~ and another
/// creature": the one object and one more beside it, which "another"
/// says as Merry, Esquire of Rohan prints it.
pub fn one_other(o: &mut Out, another: Out, at_least_one: Out) {
    alt(o, vec![another, at_least_one]);
}

/// "in the mana costs of those cards", "in those cards' mana costs":
/// the same costs, said with "of" or a possessive ([mana-symbols-in]).
pub fn mana_costs_of(o: &mut Out, of: Out, possessive: Out) {
    alt(o, vec![of, possessive]);
}

/// "its mana cost", "their mana costs": a possessive's own number.
pub fn mana_cost_or_costs(o: &mut Out) {
    any_of(o, &["mana cost", "mana costs"]);
}

/// Named rewrite [self-and-another]: "~ and at least two Zombies"
/// (Enkira, Hostile Scavenger) is "~ and at least two other Zombies":
/// the text names the object apart from those it counts.
pub fn implied_other(o: &mut Out) {
    alt(o, vec![of("other"), Out::default()]);
}

/// "the top three cards of your library", "three cards from the top of
/// your library": the same cards, named from the top down either way.
pub fn top_cards(o: &mut Out, the_top: Out, from_the_top: Out) {
    alt(o, vec![the_top, from_the_top]);
}

/// "Repeat the following process X times. Proliferate.", "Proliferate
/// X times": one action done that many times over, said either way.
pub fn times_after(o: &mut Out, process: Out, said: Out) {
    alt(o, vec![process, said]);
}

/// "a +1/+1 counter on it for each creature that died this turn" and
/// "a number of +1/+1 counters on it equal to the number of creatures
/// that died this turn": one counter per object is that many counters.
pub fn for_each_count(o: &mut Out, for_each: Out, a_number: Out) {
    alt(o, vec![for_each, a_number]);
}

/// "the creature with the greatest power", "a creature they control with
/// the greatest power": one object picked out by the post; where several
/// tie, the chooser picks among them either way.
pub fn the_greatest(o: &mut Out) {
    any_of(o, &["the", "a"]);
}

/// "from among the nonland permanents they control", "… all nonland
/// permanents they control": a description that names its set in full
/// (here by who controls it) picks out every object in it either way.
pub fn all_or_the(o: &mut Out, all: Out, the: Out) {
    alt(o, vec![all, the]);
}

/// Named rewrite [possessive-activated-abilities]: "Enchanted creature's
/// activated abilities" (Detainment Spell) is "activated abilities of
/// enchanted creature" (Pithing Needle's wording): the abilities that
/// object has, said with its owner first.
pub fn possessive_activated_abilities(o: &mut Out, of: Out, owned: Out) {
    alt(o, vec![of, owned]);
}

/// "all the cards from your hand", "all cards from your hand": the
/// article adds nothing to "all".
pub fn all_the(o: &mut Out) {
    any_of(o, &["all", "all the"]);
}

/// Named rewrite [exiled-with-it]: "put the cards exiled with it into
/// their owner's hand" (Toluz, Clever Conductor) is every card exiled with
/// this object, "all cards exiled with it" (CR 607.2a).
pub fn cards_exiled_with(o: &mut Out) {
    any_of(o, &["all", "all the", "the"]);
}

/// "shuffle the cards from your hand into your library" is every card
/// in that hand, "all cards from your hand" ([cards-in-hand]).
pub fn cards_in_hand(o: &mut Out, cards: Out) {
    // The zone's word is the renderer's pick ("from" after a verb
    // that moves it), and "in" says the same hand.
    let in_hand = Out(cards
        .0
        .iter()
        .map(|p| match p {
            Piece::Toks(t) if t[..] == [Tok::Word("from".into())] => {
                Piece::Toks(vec![Tok::Word("in".into())])
            }
            p => p.clone(),
        })
        .collect());
    let with = |art: &str, c: &Out| {
        let mut x = of(art);
        x.add(c.clone());
        x
    };
    alt(
        o,
        vec![
            with("all", &cards),
            with("all the", &cards),
            with("the", &cards),
            with("the", &in_hand),
        ],
    );
}

/// "a graveyard", "graveyards" in "target cards from graveyards": a
/// card is in one graveyard either way, the noun's number agrees with
/// the cards'.
pub fn a_graveyard(o: &mut Out) {
    any_of(o, &["a graveyard", "graveyards"]);
}

pub fn a_library(o: &mut Out) {
    any_of(o, &["a library", "libraries"]);
}

/// "your third card each turn", "your third card in a turn": the count
/// starts again each turn either way.
pub fn each_turn(o: &mut Out) {
    any_of(o, &["each turn", "in a turn"]);
}

/// "damage that would be dealt to creatures you control by red sources"
/// and "damage that red sources would deal to creatures you control";
/// "until they reveal a nonland card" and "until a nonland card is
/// revealed": the passive and the active say the same doer and object.
pub fn voice(o: &mut Out, one: Out, other: Out) {
    alt(o, vec![one, other]);
}

/// "damage that target creature would deal" and "damage target creature
/// would deal": the relative pronoun of an object clause, said or left
/// out ([prevent-source-active]).
pub fn relative_that(o: &mut Out) {
    alt(o, vec![of("that"), Out::default()]);
}

/// "for as long as this creature is on the battlefield" and "… remains
/// on the battlefield": a permanent that leaves becomes a new object
/// (CR 400.7), so the one named is there only for as long as it stays.
pub fn remains(o: &mut Out, is: Out, remains: Out) {
    alt(o, vec![is, remains]);
}

/// [exiled-with-counter]: "this card is exiled with an egg counter on
/// it" (Darigaaz Reincarnated) is "this card remains exiled and this
/// card has an egg counter on it": in exile, with the counter.
pub fn exiled_with_counter(o: &mut Out, with: Out, full: Out) {
    alt(o, vec![with, full]);
}

/// "creatures get an additional -2/-2": the bonus adds to the earlier
/// one, as any later bonus does (as with "also").
pub fn additional(o: &mut Out) {
    alt(o, vec![Out::default(), of("an additional")]);
}

/// "a card that isn't on the battlefield", "a card not on the
/// battlefield": the relative clause, or the same said without "that".
pub fn not_in(o: &mut Out, that_isnt: Out, not: Out) {
    alt(o, vec![that_isnt, not]);
}

/// "create a token with "…"" and "create a token. It has "…"": what the
/// token is created with, said inside the clause or as a sentence of
/// its own.
pub fn token_has(o: &mut Out, with: Out, it_has: Out, split: Option<Out>) {
    let mut v = vec![with, it_has];
    v.extend(split);
    alt(o, v);
}

/// Named rewrite [exactly]: "if its power is exactly 20" (Amalia
/// Benavides Aguirre) is "if its power is 20": a number compared equal
/// is that number and no other, said with or without "exactly".
pub fn exactly(o: &mut Out) {
    alt(o, vec![Out::default(), of("exactly")]);
}

/// Named rewrite [enters-tapped-and-attacking]: "create Ragavan, a
/// legendary 2/1 red Monkey creature token. Ragavan enters tapped and
/// attacking" (Kari Zev) is "create Ragavan, … token that's tapped and
/// attacking": the token is put onto the battlefield tapped and
/// attacking as it is created (CR 508.4), whichever sentence says so.
pub fn enters_tapped_and_attacking(o: &mut Out, clause: Out, sentence: Out) {
    alt(o, vec![clause, sentence]);
}

/// The token just created, said again: "the token", "it", or its name.
/// Named rewrite [token-named-after-self]: "named Koma's Coil" is a token
/// name that starts with this card's printed short name, which the card's
/// text marks as "~" (CR 201.5c); the tree holds the literal string
/// (CR 111.4), so the round trip accepts "~'s" for its first word.
pub fn token_name(o: &mut Out, name: &str) {
    match name.split_once("'s ") {
        Some((head, rest)) if !head.is_empty() && !head.contains([' ', ',']) => {
            alt(o, vec![of(name), of(&format!("~'s {rest}"))]);
        }
        _ => o.w(name),
    }
}

pub fn the_created_token(o: &mut Out, n: Num, name: Option<&str>) {
    let mut forms: Vec<Out> = match n {
        Num::Sg => vec![of("the token"), of("it")],
        _ => vec![of("the tokens"), of("they"), of("the token"), of("it")],
    };
    if let Some(name) = name {
        forms.push(of(name));
    }
    alt(o, forms);
}

/// "becomes a 2/2 creature that's still a land until end of turn" and
/// "becomes a 2/2 creature until end of turn. It's still a land.": what
/// it keeps, said inside the clause or as a sentence of its own.
pub fn still_a(o: &mut Out, clause: Out, sentence: Out) {
    alt(o, vec![clause, sentence]);
}

/// "has a loyalty counter on it", "has one or more loyalty counters on
/// it": having one is having at least one.
pub fn a_counter(o: &mut Out, a: Out, one_or_more: Out) {
    alt(o, vec![a, one_or_more]);
}

/// "If this is the first time this ability has resolved this turn, … If
/// it's the second time, …": after it is said once, the rest of the
/// phrase goes unsaid; the count is of this ability either way.
pub fn resolved_again(o: &mut Out, full: Out, short: Out) {
    alt(o, vec![full, short]);
}

/// "has cast … this turn" and "cast … this turn"; "who searches a
/// library this way" and "who searched a library this way": with "this
/// turn" or "this way" the tense says nothing more.
pub fn has_cast(o: &mut Out) {
    any_of(o, &["cast", "has cast", "have cast"]);
}

/// "if this land entered this turn or if you control a basic land" and
/// "… or you control a basic land": "if" said once for both, or again.
pub fn or_if(o: &mut Out) {
    any_of(o, &["or", "or if"]);
}

/// "you had a land enter the battlefield under your control this turn"
/// and "a land entered the battlefield under your control this turn":
/// the same event, said of the player or of the land.
pub fn had_enter(o: &mut Out, had: Out, entered: Out) {
    alt(o, vec![had, entered]);
}

/// "you've played a land this turn" (Rock Jockey) and "you played a land
/// this turn" (River of Tears): with "this turn" the tense says nothing
/// more.
pub fn you_have_played(o: &mut Out, played: Out) {
    alt(o, vec![played, of("you've played")]);
}

/// The same said of "you", where "you've" contracts "you have".
pub fn you_have_cast(o: &mut Out) {
    any_of(o, &["you cast", "you have cast", "you've cast"]);
}

/// "you faced a dilemma this turn", "you've faced …", "an opponent has
/// committed a crime …": with "this turn" the tense says nothing more.
pub fn did_this_turn(o: &mut Out, you: bool, past: &str) {
    let forms: Vec<String> = if you {
        vec![
            format!("you {past}"),
            format!("you have {past}"),
            format!("you've {past}"),
        ]
    } else {
        vec![past.into(), format!("has {past}"), format!("have {past}")]
    };
    alt(o, forms.iter().map(|f| of(f)).collect());
}

/// "you haven't cast a spell this turn", "you didn't cast a spell this
/// turn": with "this turn" the tense says nothing more.
/// Named rewrite [not-begun-extra-turn]: "you control a Whale and haven't
/// begun …" -> "you control a Whale and you haven't begun …" (H.M.S.
/// Bounty): English drops the second "you" of two conditions on one
/// player.
pub fn subject_said_once(o: &mut Out, again: Out, once: Out) {
    alt(o, vec![again, once]);
}

/// "it hasn't dealt damage yet", "they haven't dealt combat damage yet"
/// (Ruric Thar): the verb agrees with a pronoun whose number the tree
/// doesn't hold ([not-dealt-damage-yet]).
pub fn hasnt_or_havent(o: &mut Out) {
    any_of(o, &["hasn't", "haven't"]);
}

pub fn hasnt_cast(o: &mut Out) {
    any_of(o, &["haven't cast", "hasn't cast", "didn't cast"]);
}

/// "the life you lost this turn" and "the amount of life you lost this
/// turn": the same amount, the second counted aloud.
pub fn the_life(o: &mut Out) {
    any_of(o, &["the life", "the amount of life"]);
}

/// "you gained 3 or more life this turn" and "you've gained …": with
/// "this turn" the simple past and the present perfect say the same.
pub fn perfect(o: &mut Out, simple: Out, perfect: Out) {
    alt(o, vec![simple, perfect]);
}

pub fn did_tense(o: &mut Out, past: &str, present: Out) {
    alt(o, vec![of(past), present]);
}

/// "each graveyard", "all graveyards"; "each opponent", "your
/// opponents" (the opponents of CR 102.2–102.3): the same set, one at a
/// time or together.
pub fn all_graveyards(o: &mut Out) {
    any_of(o, &["all graveyards", "each graveyard"]);
}

pub fn each_opponent(o: &mut Out) {
    any_of(
        o,
        &[
            "each opponent",
            "your opponents",
            "all opponents",
            "each of your opponents",
        ],
    );
}

/// "Each player can't gain life", "Players can't gain life": a rule
/// said of every player, one at a time or together.
pub fn each_player(o: &mut Out) {
    any_of(o, &["each player", "players"]);
}

/// [must-be-blocked-this-turn]: "must be blocked each combat this turn
/// if able" (Anzrag) is the same requirement, held in every combat of
/// the turn either way (CR 509.1c).
pub fn must_be_blocked_this_turn(o: &mut Out) {
    any_of(
        o,
        &[
            "must be blocked this turn if able",
            "must be blocked each combat this turn if able",
        ],
    );
}

/// Named rewrite [choose-target-players-each]: "Choose two target
/// players. Each of them searches …" (Scheming Symmetry) is "two target
/// players each search …".
pub fn choose_target_players_each(o: &mut Out, plain: Out, chosen: Out) {
    alt(o, vec![plain, chosen]);
}

/// The same, with the verb agreeing: "each player doesn't lose",
/// "players don't lose" (Upwelling).
pub fn each_player_verb(o: &mut Out, singular: &str, plural: &str) {
    alt(
        o,
        vec![
            of(&format!("each player {singular}")),
            of(&format!("players {plural}")),
        ],
    );
}

/// Named rewrite [any-player-controls]: "as long as any player controls a
/// black permanent" (Knight of Grace) is "as long as a player controls
/// …": some player does, so the two say one condition.
pub fn any_player(o: &mut Out) {
    any_of(o, &["a player", "any player"]);
}

/// "shuffle", "shuffle your library": a player shuffles only a library
/// (CR 701.24a), and the one an instruction means is their own.
pub fn a_any(o: &mut Out) {
    any_of(o, &["a", "any"]);
}

/// Named rewrite [one-of-each]: "instead create one of each" (Academy
/// Manufactor) is "instead create that many Clue tokens, that many Food
/// tokens, and that many Treasure tokens", the Scryfall ruling's words,
/// one `Create` of each predefined token the replaced event names.
pub fn one_of_each(o: &mut Out, spelled: Out) {
    alt(o, vec![spelled, of("create one of each")]);
}

/// Named rewrite [graveyard-with]: "for each graveyard with seven or more
/// cards in it" (The Master of Lake-town) is "for each player with seven
/// or more cards in their graveyard": every player has one graveyard
/// (CR 404.1), so the graveyards are counted by their owners.
pub fn graveyard_with(o: &mut Out, k: u32, n: Num) {
    let said = |noun: &str, tail: &str| {
        let mut x = Out::default();
        x.noun(noun, n);
        x.w("with");
        super::syn::number(&mut x, k);
        x.w("or more cards in");
        x.w(tail);
        x
    };
    alt(
        o,
        vec![said("player", "their graveyard"), said("graveyard", "it")],
    );
}

/// Named rewrite [all-colors]: "a 1/1 Fish creature token that's all
/// colors" (The Fish Brewer) is a white, blue, black, red, and green
/// token: "all colors" is each of the five (CR 105.1).
pub fn all_colors(o: &mut Out, spelled: Out, all: Out) {
    alt(o, vec![spelled, all]);
}

/// Named rewrite [except-self]: "return all cards exiled with this
/// Vehicle except this card" (Mechtitan Core) is "other than this
/// card": the card itself left out.
pub fn other_than_self(o: &mut Out, me: Out) {
    let mut other = of("other than");
    other.add(me.clone());
    let mut except = of("except");
    except.add(me);
    alt(o, vec![other, except]);
}

/// "The token has enchant creature and "…"" (Scriv), "It has "…"": the
/// token just created, by its noun or a pronoun.
pub fn the_token(o: &mut Out, n: Num) {
    if n == Num::Pl {
        any_of(o, &["the tokens", "those tokens", "they"]);
    } else {
        any_of(o, &["the token", "that token", "it"]);
    }
}

/// Named rewrite [except-for]: "destroy all creatures except creatures
/// chosen this way" (Unstable Glyphbridge) is "except for creatures
/// chosen this way": the same exclusion, with or without "for".
pub fn except_for(o: &mut Out) {
    alt(o, vec![of("except for"), of("except")]);
}

/// Named rewrite [twice-mana]: "pays twice {X}" (Thassa's Intervention)
/// is "pays {X}{X}".
pub fn twice_mana(o: &mut Out, m: &Mana) {
    let mut two = Out::default();
    super::mana(&mut two, m);
    let mut once = of("twice");
    once.tok(Tok::Sym(m.0[0].clone()));
    alt(o, vec![two, once]);
}

/// Named rewrite [one-of-them]: "look at the top two cards of your
/// library. Put one into your hand" (Faerie Snoop) is "put one of them
/// into your hand": a bare number names the cards just found.
pub fn one_of_them(o: &mut Out) {
    alt(o, vec![of("of them"), Out::default()]);
}

/// Named rewrite [an-additional-time]: "Whenever you investigate for
/// the first time each turn, investigate an additional time" (Erdwal
/// Illuminator) is "…, investigate": the action once more, said only
/// after a trigger on that same action.
pub fn an_additional_time(o: &mut Out) {
    alt(o, vec![Out::default(), of("an additional time")]);
}

/// Named rewrite [at-end-of-combat]: "at end of combat" (Fortune, Loyal
/// Steed; Dorothea) is "at the beginning of the end of combat step":
/// abilities that trigger "at end of combat" trigger as that step
/// begins (CR 511.2).
/// Named rewrite [each-player-chose]: "each permanent chosen this way"
/// (Druid of Purification) is what "those permanents" or "them" says
/// in the sentence after each player chose (The Legend of Yangchen,
/// Dredge the Mire): every object the players chose. After "For each
/// opponent, choose …" Oracle also says it "the chosen cards" (Ensign
/// Pavel Chekov, Kitesail Larcenist).
pub fn each_player_chose(o: &mut Out, spelled: Out, those: Out, the_chosen: Out) {
    alt(o, vec![spelled, those, the_chosen]);
}

/// Named rewrite [revealed-until]: "reveals cards from the top of
/// their library until they reveal a land card, then puts those cards
/// into their graveyard" (Balustrade Spy, Mirko Vosk) says "all cards
/// revealed this way" as "those cards": the land and every card
/// revealed before it (Mirko Vosk's ruling).
pub fn revealed_until(o: &mut Out, spelled: Out) {
    alt(o, vec![spelled, of("those cards")]);
}

/// Named rewrite [prevent-duration-first]: "prevent all combat damage
/// that would be dealt this turn to Dogs you control" (Pack Leader,
/// Divine Light, Obscuring Haze) says the duration before the recipient or source; the same
/// shield as "dealt to Dogs you control this turn" (CR 615.1).
pub fn prevent_duration_first(o: &mut Out, spelled: Out, first: Out) {
    alt(o, vec![spelled, first]);
}

/// Named rewrite [chosen-counter]: after "choose a counter on target
/// permanent", one counter of the chosen kind is "a counter of that
/// kind"; Oracle says it "another of those counters", "another
/// counter of that kind" or "an additional counter of that kind" when
/// put (Clockspinning, Tivit), and "that counter" when removed.
pub fn chosen_counter(o: &mut Out, put: bool) {
    let mut v = vec![of("a counter of that kind")];
    if put {
        v.extend([
            of("another of those counters"),
            of("another counter of that kind"),
            of("an additional counter of that kind"),
        ]);
    } else {
        v.push(of("that counter"));
    }
    alt(o, v);
}

pub fn at_end_of_combat(o: &mut Out, spelled: Out) {
    alt(o, vec![spelled, of("at end of combat")]);
}

/// [at-end-of-combat]: "At end of combat on your turn", "At the end of
/// combat on your turn" (Sidequest: Play Blitzball) is "at the beginning
/// of your end of combat step" (CR 511.2).
pub fn at_end_of_combat_on_your_turn(o: &mut Out, spelled: Out) {
    alt(
        o,
        vec![
            spelled,
            of("at end of combat on your turn"),
            of("at the end of combat on your turn"),
        ],
    );
}

/// Named rewrite [target-before-delayed]: "destroy target blocking
/// creature at end of combat" (Silent Assassin) is "choose target
/// blocking creature. At the beginning of the end of combat step,
/// destroy it": the target is chosen as the ability is put on the stack
/// (CR 601.2c, 602.2b), not when the delayed trigger does its work.
pub fn target_before_delayed(o: &mut Out, apart: Out, joined: Out) {
    alt(o, vec![apart, joined]);
}

/// Named rewrite [target-before-copy]: "each other creature becomes a
/// copy of target nonlegendary creature" (Mirrorweave) is "choose
/// target nonlegendary creature. Each creature other than it becomes a
/// copy of it": the target is chosen as the spell is cast (CR 601.2c),
/// and "other" is other than it.
pub fn target_before_copy(o: &mut Out, apart: Out, joined: Out) {
    alt(o, vec![apart, joined]);
}

/// Named rewrite [legendary-token-name]: "create Primo, the
/// Indivisible, a legendary 0/0 green and blue Fractal creature token"
/// (Zimone) is "create a legendary 0/0 green and blue Fractal creature
/// token named Primo, the Indivisible": the name the token has (CR
/// 111.4), said before the token it names.
pub fn legendary_token_name(o: &mut Out, spelled: Out, name_first: Out) {
    alt(o, vec![spelled, name_first]);
}

/// Named rewrite [printed-the-step]: a printed trigger's "At the
/// beginning of the end step" (Nalfeshnee, Biovisionary) is "each end
/// step": a triggered ability triggers whenever its event occurs (CR
/// 603.2), on every turn.
pub fn printed_each_step(o: &mut Out) {
    any_of(o, &["each", "the"]);
}

/// "is put into a graveyard", "… from anywhere": an event that names
/// no zone it comes from happens from any.
pub fn from_anywhere(o: &mut Out, said: Out) {
    alt(o, vec![Out::default(), said]);
}

/// "put one of those cards back on top of your library": "back" says
/// the card goes where it was looked at, which the zone already names.
pub fn back(o: &mut Out) {
    alt(o, vec![Out::default(), of("back")]);
}

pub fn shuffle_library(o: &mut Out) {
    alt(
        o,
        vec![Out::default(), of("your library"), of("their library")],
    );
}

// ---------------------------------------- made identical by the rules

/// "except it's an artifact" and "except it's an artifact and it loses
/// all other card types": an effect that sets a card type replaces the
/// existing ones (CR 205.1a), so the loss is said or not.
pub fn loses_other_card_types(o: &mut Out) {
    let mut said = Vec::new();
    for f in [
        "and it loses all other card types",
        "and loses all other card types",
        "and they lose all other card types",
        "and lose all other card types",
    ] {
        said.push(of(f));
    }
    said.push(Out::default());
    alt(o, said);
}

/// "Pay {E}{E}: …", "Replicate—Pay {E}{E}{E}" and "{E}{E}: …": a cost
/// of energy symbols is paid whether or not the verb is said; to pay
/// {E} is to remove an energy counter (CR 107.14).
pub fn pay(o: &mut Out, bare: Out, said: Out) {
    alt(o, vec![bare, said]);
}

/// Named rewrite [control-player-turn]: "You control target player
/// during that player's next turn" (Mindslaver) is "you gain control
/// of target player during that player's next turn" (Emrakul, the
/// Promised End): one effect, CR 724.1.
pub fn control_player_turn(o: &mut Out, gain: Out, control: Out) {
    alt(o, vec![gain, control]);
}

/// Named rewrite [control-player-turn]: "during their next turn" after
/// "target opponent" is "during that player's next turn".
pub fn that_players_or_their(o: &mut Out) {
    alt(o, vec![of("that player's"), of("their")]);
}

/// Named rewrite [life-total-cant-change]: "Your life total can't
/// change" (Platinum Emperion) is "you can't gain or lose life", as its
/// reminder text says, CR 119.7 and 119.8's two rules.
pub fn life_total_cant_change(o: &mut Out, each: Out, total: Out) {
    alt(o, vec![each, total]);
}

/// "the number of cards put into their graveyard", "… cards that were
/// put into …": the relative clause said or left out, one meaning.
pub fn that_were(o: &mut Out) {
    alt(o, vec![Out::default(), of("that were")]);
}

/// Named rewrite [descended]: "you descended this turn" (Ruin-Lurker
/// Bat) is "a permanent card was put into your graveyard from anywhere
/// this turn", CR 700.11's own words.
pub fn descended(o: &mut Out, spelled: Out, said: Out) {
    alt(o, vec![spelled, said]);
}

/// Named rewrite [each-card-of-those]: "Look at the top five cards of your
/// library. For each card, put that card into your graveyard" (Moonlight
/// Bargain) is "for each of those cards": a card named by its noun alone
/// is in no zone the loop could range over, so it is one of the cards just
/// looked at ([each-of-those]).
pub fn each_card_of_those(o: &mut Out, of_those: Out) {
    alt(o, vec![of_those, out(|o| o.w("card"))]);
}

/// Named rewrite [those-tokens-plus]: "those tokens plus a Clue token are
/// created instead" (Case of the Pilfered Proof) is "those tokens plus an
/// additional Clue token" (Peregrin Took): the tokens named after "plus"
/// are on top of those, "the additional Squirrel tokens" of Chatterfang's
/// ruling.
pub fn those_tokens_plus(o: &mut Out, additional: Out, plain: Out) {
    alt(o, vec![additional, plain]);
}

/// Named rewrite [difference-between]: "the difference between that
/// creature's power and its toughness" (Jaws of Defeat) is "… power and
/// toughness" (Doran, Besieged by Time): the second stat is the same
/// object's, said with or without "its".
pub fn difference_same_object(o: &mut Out, bare: Out, its: Out) {
    alt(o, vec![bare, its]);
}

/// Named rewrite [owner-of-each]: "the owner of each card exiled with
/// this Saga puts that card on the bottom of their library" (Trial of a
/// Time Lord) is "for each card exiled with this Saga, its owner puts
/// that card …": each object's own owner or controller does the verb,
/// one object at a time, as "for each" says (CR 608.2c, the
/// instructions as written; Aetherspouts, Curse of the Swine).
pub fn owner_of_each(o: &mut Out, for_each: Out, owner_of: Out) {
    alt(o, vec![for_each, owner_of]);
}

/// Named rewrite [any-card-name]: "look at an opponent's hand, then
/// choose any card name" (Sorcerous Spyglass) is "choose a card name":
/// CR 201.4, the name of any card in the Oracle card reference, seen or
/// not, either way. The tree is `Choice::CardName` of a bare card.
pub fn any_card_name(o: &mut Out) {
    alt(o, vec![of("a card name"), of("any card name")]);
}

/// Named rewrite [static-gain-is-have]: "Lands your opponents control
/// with the chosen name lose all land types and abilities, and they gain
/// "{T}: Add one mana of any color."" (Alpine Moon) is "… and have …". A
/// static ability's effect isn't locked in and applies at any moment to
/// whatever its text indicates (CR 611.3a), so an ability its objects
/// "gain" is one they have while it applies; the tree is
/// `Static::HasAbility` either way.
pub fn static_gain_is_have(o: &mut Out, n: Num) {
    let mut have = Out::default();
    have.verb("have", n);
    let mut gain = Out::default();
    gain.verb("gain", n);
    alt(o, vec![have, gain]);
}

/// Named rewrite [until-no-one]: "Repeat this process until no one puts
/// a card onto the battlefield" (Hypergenesis, Eureka) is "If a card is
/// put onto the battlefield this way, repeat this process": the process
/// stops after a pass in which no player put one, and goes again after
/// any other (Hypergenesis's ruling).
pub fn until_no_one(o: &mut Out, spelled: Out, printed: Out) {
    alt(o, vec![spelled, printed]);
}

/// Named rewrite [do-the-same-for]: "Return all non-Aura enchantment
/// cards from your graveyard to the battlefield, then do the same for
/// Aura cards" (Estrid, the Masked) is the move said again of the Aura
/// cards, after the first, "then return all Aura cards from your
/// graveyard to the battlefield".
pub fn do_the_same_for(o: &mut Out, spelled: Out, printed: Out) {
    alt(o, vec![spelled, printed]);
}

/// Named rewrite [pile-of-choice]: "Exile the pile of an opponent's
/// choice" (Death or Glory) is "An opponent chooses one of those piles.
/// Exile that pile", as Steam Augury prints it.
pub fn pile_of_choice(o: &mut Out, spelled: Out, printed: Out) {
    alt(o, vec![spelled, printed]);
}

/// Named rewrite [when-is-whenever]: a printed "When this creature
/// enters" (Oblivion Ring) is "whenever this creature enters". CR 603.1
/// writes every trigger "[When/Whenever/At] [trigger condition or event],
/// [effect]", CR 603.2 triggers each whenever its event matches, and CR
/// 113.3c names the three words alike; no rule reads a printed "when"
/// differently. The tree holds no word for it (a once-only trigger with a
/// duration is `DelayedWhen`, CR 603.7b), so the renderer says
/// "whenever" and the Oracle "when" is taken through this rewrite.
/// [any-player-may]: "any opponent may sacrifice a creature" is
/// "each opponent may …", each in turn order (Desecration Demon's
/// ruling).
pub fn any_player_may(o: &mut Out, each: Out, any: Out) {
    alt(o, vec![each, any]);
}

/// [any-player-may]: "if a player does" / "if no one does", "if no
/// player does": whether any of the group took the option.
pub fn group_did(o: &mut Out, usual: Out, did: bool) {
    let forms: &[&str] = if did {
        // "either" after an option of two instructions (Worms of the
        // Earth) says nothing more: taking either is taking it.
        &["a player does", "a player does either"]
    } else {
        &["no one does", "no player does"]
    };
    let mut v = vec![usual];
    v.extend(forms.iter().map(|w| of(w)));
    alt(o, v);
}

/// Named rewrite [article-said-once]: "deals damage to an opponent or
/// battle" (Bloodfeather Phoenix) is "to an opponent or a battle": one
/// article for both nouns of the `Or`, which names one recipient of
/// either kind either way.
pub fn article_said_once(o: &mut Out, full: Out, once: Out) {
    alt(o, vec![full, once]);
}

/// Named rewrite [paid-one-or-more-times]: after "you may pay {1}{W} any
/// number of times", "When you pay this cost one or more times" (the
/// Adversaries) is "When you do" (Hawkeye, Master Marksman): a reflexive
/// trigger (CR 603.12) on having paid at all, as Tainted Adversary's
/// ruling says: "After you pay the {2}{B} cost one or more times, a second
/// ability triggers."
pub fn paid_one_or_more_times(o: &mut Out, said: Out, done: Out) {
    alt(o, vec![said, done]);
}

/// Named rewrite [cast-additional]: "Each player who has cast a
/// nonartifact spell this turn can't cast additional nonartifact
/// spells" (Ethersworn Canonist) is "Each player can't cast more than
/// one nonartifact spell each turn": its ruling, "each player can cast
/// … a maximum of one nonartifact spell", counting the spells cast
/// before it entered.
pub fn cast_additional(o: &mut Out, more_than_one: Out, additional: Out) {
    alt(o, vec![more_than_one, additional]);
}

/// Named rewrite [already-control]: "for each Angel you already
/// control" (Giada, Font of Hope) is "for each Angel you control": a
/// count a permanent's entering replacement takes is taken before it
/// is on the battlefield (CR 614.1c), so it never counts itself.
pub fn already_control(o: &mut Out) {
    alt(o, vec![of("you control"), of("you already control")]);
}

/// Named rewrite [copy-is-with]: "except it's a 6/6 green Dinosaur
/// creature with trample" (Dino DNA) is "except it's a 6/6 green
/// Dinosaur creature and it has trample": both are values the copy has
/// in place of the copied ones (CR 707.9b).
/// After an `Is` that sets a card type, "and it loses all other card
/// types" may follow the keywords (Imposter Mech).
pub fn copy_is_with(o: &mut Out, has: Out, keywords: &[Keyword], typed: bool) {
    let mut with = of("with");
    super::keyword_list(&mut with, keywords);
    let mut said = vec![has, with.clone()];
    if typed {
        for f in [
            "and it loses all other card types",
            "and loses all other card types",
        ] {
            let mut w = with.clone();
            w.w(f);
            said.push(w);
        }
    }
    alt(o, said);
}

/// Named rewrite [no-x-on-battlefield]: "if no creatures are on the
/// battlefield" (Pestilence) is "if there are no creatures on the
/// battlefield": both count the creatures there at zero.
pub fn no_x_on_battlefield(o: &mut Out, there: Out, are: Out) {
    alt(o, vec![there, are]);
}

/// Named rewrite [passive-reveal-put]: "that card is revealed and put
/// on the bottom of that player's library" (Wheel of Sun and Moon) is
/// "reveal that card and put it on the bottom of that player's library",
/// done by the ability's controller.
pub fn passive_reveal_put(o: &mut Out, active: Out, passive: Out) {
    alt(o, vec![active, passive]);
}

/// Named rewrite [from-revealed-hand]: the cards of a hand just
/// revealed or looked at are "it" (the hand) or "those cards" (Silent-
/// Blade Oni's "cast a spell from among those cards").
pub fn from_hand(o: &mut Out) {
    alt(o, vec![of("from it"), of("from among those cards")]);
}

pub fn when_is_whenever(o: &mut Out) {
    alt(o, vec![of("whenever"), of("when")]);
}

/// "When this creature enters and whenever an opponent draws …" and
/// "Whenever this creature enters or an opponent draws …": one
/// ability with two trigger conditions either way (CR 603.1b).
pub fn trigger_conditions(o: &mut Out, one: Out, two: Out) {
    alt(o, vec![one, two]);
}

/// A move between zones with "put" or "return", or "put them back"
/// after looking at the top of a library: the zone change is the same
/// event whatever the verb (CR 400.6 names it by where the object goes
/// from and to), and "back" is the top of the library they came from.
pub fn move_verb(o: &mut Out, forms: Vec<Out>) {
    alt(o, forms);
}

/// "protection from each color" and "protection from white, from blue,
/// from black, from red, and from green": there are five colors (CR
/// 105.1).
pub fn each_color(o: &mut Out, each: Out, listed: Out) {
    alt(o, vec![each, listed]);
}

/// "becomes a 4/4" and "has base power and toughness 4/4": both set
/// power and toughness in layer 7b (CR 613.4b).
pub fn base_pt(o: &mut Out, becomes: Out, base: Out) {
    alt(o, vec![becomes, base]);
}

/// "target creature has base power 0 until end of turn" (Island of
/// Wak-Wak) and "its base power becomes 0": both set the base power alone
/// in layer 7b (CR 613.4b) ([has-base-power]).
pub fn has_base_power(o: &mut Out, becomes: Out, has: Out) {
    alt(o, vec![becomes, has]);
}

/// Named rewrite [loses-and-becomes]: "loses all abilities, becomes a
/// Coward in addition to its other types, and has base power and toughness
/// 1/1" (Curious Colossus) is "loses all abilities and becomes a 1/1 Coward
/// in addition to its other types": one effect, its size said last (CR
/// 613.4b).
pub fn size_said_last(o: &mut Out, inline: Out, last: Out) {
    alt(o, vec![inline, last]);
}

/// Named rewrite [has-no-abilities]: "it has no abilities" (Xu-Ifit) is
/// "it loses all abilities": both remove every ability in layer 6 (CR
/// 613.1f).
pub fn has_no_abilities(o: &mut Out, loses: Out, none: Out) {
    alt(o, vec![loses, none]);
}

/// Named rewrite [twice-said-duration]: "has base power and toughness 4/2
/// until end of turn and gains first strike until end of turn" (Battlegate
/// Mimic) is "has base power and toughness 4/2 and gains first strike until
/// end of turn": one subject, one duration for both halves.
pub fn twice_said_duration(o: &mut Out, once: Out, twice: Out) {
    alt(o, vec![once, twice]);
}

/// "enters" and "enters the battlefield": the phrase "has been
/// shortened to simply 'enters' in rules text" (CR glossary, "Enters
/// the Battlefield").
/// Named rewrite [counter-choice]: "put your choice of a +1/+1, first
/// strike, or trample counter on that creature" (Assaultron Dominator)
/// is "put a +1/+1, first strike, or trample counter on that creature"
/// (Reluctant Role Model): CR 608.2d gives the choice an effect offers
/// to the player applying it either way, so the tree holds only the
/// kinds.
pub fn your_choice_of(o: &mut Out) {
    alt(o, vec![Out::default(), of("your choice of")]);
}

pub fn the_battlefield(o: &mut Out) {
    alt(o, vec![Out::default(), of("the battlefield")]);
}

/// "precombat main phase" and "first main phase": only the first main
/// phase of a turn is precombat (CR 505.1a). "Second main phase" is not
/// "postcombat main phase" (CR 505.1b counts main phases), so the tree
/// keeps those two apart.
pub fn precombat_main(o: &mut Out) {
    any_of(o, &["precombat main phase", "first main phase"]);
}

/// The library a card goes to: "its owner's library", "their library",
/// "your library"; and "on top" for "on top of its owner's library". A
/// card that would go to another player's library goes to its owner's
/// (CR 400.3), so each says the same.
pub fn owners_library(o: &mut Out) {
    any_of(
        o,
        &[
            "its owner's library",
            "their library",
            "your library",
            "their owners' libraries",
            "their owner's library",
        ],
    );
}

pub fn of_library(o: &mut Out, said: Out) {
    alt(o, vec![said, Out::default()]);
}

/// "protection from spells, protection from Spirits" and "protection
/// from spells and from Spirits": the second is shorthand for the
/// first, two separate protection abilities (CR 702.16g).
pub fn and_from(o: &mut Out, listed: Out, and_from: Out) {
    alt(o, vec![listed, and_from]);
}

/// "its graveyard", "its owner's graveyard": an object's hand, library
/// or graveyard is only ever its owner's (CR 400.3), so a bare "its"
/// before one names the owner's. "Its controller's graveyard" is
/// another player's for a stolen permanent, and its own tree.
pub fn its_owners(o: &mut Out) {
    any_of(o, &["its owner's", "their owner's", "its"]);
}

/// "in addition to its other types" and "… its other land types" after
/// land subtypes alone: a land given a land type in addition to its own
/// keeps its land types (CR 305.7), and no land subtype touches a card
/// type or supertype, so the rest it keeps either way (CR 205.1b).
/// "are Juggernauts in addition to their other types" and "… their
/// other creature types": setting a creature type in addition keeps the
/// creature types it had, and no creature subtype touches a card type,
/// supertype or other subtype (CR 205.1a, 205.1b).
pub fn other_creature_types(o: &mut Out) {
    any_of(
        o,
        &[
            "in addition to its other types",
            "in addition to its other creature types",
            "in addition to their other types",
            "in addition to their other creature types",
        ],
    );
}

pub fn other_land_types(o: &mut Out) {
    any_of(
        o,
        &[
            "in addition to its other types",
            "in addition to its other land types",
            "in addition to their other types",
            "in addition to their other land types",
        ],
    );
}

/// Named rewrite [all-creature-types]: "is all creature types" (Stalactite
/// Dagger) is "is every creature type", what changeling means (CR 702.73a).
pub fn every_creature_type(o: &mut Out) {
    alt(
        o,
        vec![
            out(|o| o.w("every creature type")),
            out(|o| o.w("all creature types")),
        ],
    );
}

/// Named rewrite [groups-and-groups]: "Goblins you control and Elementals
/// you control" is "Goblins and Elementals you control", the shared posts
/// said with each group.
pub fn groups_each(o: &mut Out, once: Out, each: Out) {
    alt(o, vec![once, each]);
}

/// Named rewrite [differently-named-control]: "you control five or more
/// differently named lands" is "five or more lands with different names":
/// each of them named differently from the others.
pub fn differently_named(o: &mut Out, spelled: Out, named: Out) {
    alt(o, vec![spelled, named]);
}

/// Named rewrite [double-life-total]: "Double your life total" (Live Long
/// and Prosper, Enduring Angel, Revival // Revenge) is "your life total
/// becomes twice your life total": the player gains or loses the life
/// that makes it so (CR 701.10d).
pub fn double_life_total(o: &mut Out, spelled: Out, double: Out) {
    alt(o, vec![spelled, double]);
}

/// Named rewrite [another-card]: "draw another card" (Hymn of the Faller,
/// Imoen, Tevesh Szat) is "draw an additional card": one card more.
pub fn another_card(o: &mut Out, additional: Out) {
    alt(o, vec![additional, of("another card")]);
}
