//! imbl's `Vector::retain` is wrong past one chunk (src/vector.rs), and
//! `Keep::keep` is what the engine uses instead.

use chancellor_of_the_spires::vector::Keep;
use imbl::Vector;

/// Built by pushing to the front, as cards are put on top of a library:
/// 0..n, the last pushed first.
fn pushed_to_front(n: u32) -> Vector<u32> {
    let mut v = Vector::new();
    for i in 0..n {
        v.push_front(i);
    }
    v
}

fn kept(n: u32) -> Vec<u32> {
    (0..n).rev().filter(|x| x % 3 != 0).collect()
}

#[test]
fn keep_is_retain_on_a_vector_of_several_chunks() {
    for n in 0..300 {
        let mut v = pushed_to_front(n);
        v.keep(|x| x % 3 != 0);
        assert_eq!(v.iter().copied().collect::<Vec<_>>(), kept(n), "{n}");
    }
}

/// The bug the workaround stands in for, still there: when this fails,
/// imbl has fixed `retain`, and src/vector.rs and the ban in clippy.toml
/// can go.
#[test]
#[allow(clippy::disallowed_methods)]
fn imbl_retain_is_still_wrong() {
    let mut v = pushed_to_front(67);
    v.retain(|x| x % 3 != 0);
    assert_ne!(v.iter().copied().collect::<Vec<_>>(), kept(67));
}
