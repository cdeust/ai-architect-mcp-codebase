# A dependency tree with a known vulnerability

`scripts/run-supply-chain-audit.sh` runs `cargo audit` and `cargo deny` on this
tree before it runs them on the repository's. It must find RUSTSEC-2021-0003, a
buffer overflow in `SmallVec::insert_many` that affects `smallvec` 1.6.0 (fixed
in 1.6.1). A tool that does not report it here proves nothing when it reports
nothing on the repository.

The files are not named `Cargo.toml` and `Cargo.lock`, so no dependency scanner
reads this tree as one the repository ships. The script copies them to a
temporary directory under those names, with an empty `src/lib.rs`.
`vulnerable.lock` was written by `cargo generate-lockfile` from `manifest.toml`.
