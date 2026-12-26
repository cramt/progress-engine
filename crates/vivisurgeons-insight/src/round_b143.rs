//! Batch 143's readings, each with the near miss its guard refuses.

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

fn round_trips(ls: &[Line]) {
    for l in ls {
        assert!(matches!(l.round_trip(), Some(Ok(()))), "{}", l.text);
    }
}

#[test]
fn your_own_create_instead_is_the_replaced_tokens_as_another() {
    // Fisher's Talent, Jinnie Fay ([tokens-created-as]).
    let (a, ls) = trees(
        "Enchantment",
        "If you would create a Fish token, create a 3/3 blue Shark creature token instead.",
    );
    assert!(
        a.contains("instead: [CreateThoseAs { by: Player(You), n: ThatMany, token: Token {"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Creature",
        "If you would create one or more tokens, you may instead create that many 2/2 green Cat creature tokens with haste or that many 3/1 green Dog creature tokens with vigilance.",
    );
    assert!(
        b.contains("May { who: You, then: [Or([CreateThoseAs { by: Player(You), n: ThatMany"),
        "{b}"
    );
    assert!(!b.contains("Create { who"), "{b}");
    round_trips(&ls);
    // Near miss: two Sharks for one Fish is not the Fish created as
    // something else; it stays a creation of new tokens.
    let (c, _) = trees(
        "Enchantment",
        "If you would create a Fish token, create two 3/3 blue Shark creature tokens instead.",
    );
    assert!(c.contains("instead: [Create { who: You, n: N(2)"), "{c}");
    assert!(!c.contains("CreateThoseAs"), "{c}");
    // Near miss: two creations (Bilbo) are not one token's new face.
    let (d, _) = trees(
        "Creature",
        "If you would create a Food token, instead create a Food token and a Treasure token.",
    );
    assert!(d.contains("instead: [Create { who: You, n: N(1)"), "{d}");
    assert!(!d.contains("CreateThoseAs"), "{d}");
}
