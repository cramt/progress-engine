//! A stand-in for imbl's `Vector::retain`, which keeps the wrong elements
//! of a vector of several chunks when one of them was filled from the
//! front. It moves the kept ones down with `FocusMut::swap`, whose
//! pointer into a chunk starts at the chunk's storage, not its first
//! element (imbl-sized-chunks' `Chunk::as_mut_slice_ptr` ignores `left`),
//! so it reads and writes slots below it, some never written. A library
//! with cards put on top of it is such a vector: one card taken out of it
//! left garbage ids in it. Found in imbl 7.0.2, 7.0.1, 7.0.0 and 6.1.0,
//! with no upstream issue yet. clippy.toml bans `retain` and the
//! `FocusMut` calls; remove this, and those bans, once
//! `imbl_retain_is_still_wrong` in tests/vector.rs fails on a new imbl.

use imbl::Vector;

pub trait Keep<A> {
    /// What `Vec::retain` does: keep the elements `f` keeps, in order.
    fn keep(&mut self, f: impl FnMut(&A) -> bool);
}

impl<A: Clone> Keep<A> for Vector<A> {
    fn keep(&mut self, mut f: impl FnMut(&A) -> bool) {
        *self = self.iter().filter(|a| f(a)).cloned().collect();
    }
}
