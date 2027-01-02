//! What the sites of one file may cost. Nothing that a repository holds may keep the index from its end, and the work of a
//! call grows with more than its own text: with the overloads of its name, their parameters, and the supertypes of each
//! argument, read again in every body around it.
use std::cell::Cell;

/// The steps that a file may take: this many, and as many for each of its expressions. A step is the reading of an
/// expression, a candidate, or a question on two types. Past them the sites are left undecided.
/// source: a policy value, far over what real code takes: at most 97,021 steps for a file, and 193 for each expression of one,
/// over the sources of twelve public applications (1 January 2027).
const OF_A_FILE: u64 = 1_000_000;
const OF_AN_EXPRESSION: u64 = 1_000;

/// What a name asks of each `import static .. .*`: the class is looked for by its path.
/// source: a policy value, about what the other steps take: 13,333 such imports over 20,000 calls took 31 s (1 January 2027).
pub(super) const OF_AN_IMPORT: usize = 8;

thread_local! {
    /// What is left for the file that this thread walks. Out of a walk there is no end: what is computed once for all files
    /// must not depend on the one that asked first.
    static LEFT: Cell<u64> = const { Cell::new(u64::MAX) };
}

/// Gives the walk of a file what it may take, and takes back the rest after it.
pub(super) fn with<T>(expressions: usize, walk: impl FnOnce() -> T) -> T {
    LEFT.set(OF_A_FILE + OF_AN_EXPRESSION * expressions as u64);
    let found = walk();
    LEFT.set(u64::MAX);
    found
}

/// Computes what is kept for all files, with what a file without expressions may take: the same for whoever asks first.
pub(super) fn once<T>(compute: impl FnOnce() -> T) -> T {
    let left = LEFT.replace(OF_A_FILE);
    let found = compute();
    LEFT.set(left);
    found
}

/// Takes `steps`. False when the file has no more, and then nothing that it says is proved.
pub(super) fn spend(steps: usize) -> bool {
    let left = LEFT.get().saturating_sub(steps as u64);
    LEFT.set(left);
    left > 0
}

pub(super) fn is_out() -> bool {
    LEFT.get() == 0
}
