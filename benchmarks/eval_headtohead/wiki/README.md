# Citation checks for issue #197

This offline utility scores an ordered batch of citation occurrences against
an independently prepared symbol index. It runs no evaluation arm and writes
no files. The benchmark still needs a committed pre-registration before any
arm runs. Keep the export, reference and citation batches separate.

## Inputs and commands

Use Python 3.11+ from this directory. Supply a frozen source export with no
Git metadata, symlinks or special files. The export should contain exactly
the files that will be measured. Keep the source immutable throughout.

```sh
python3 -B citations.py pin /path/to/export
python3 -B citations.py score /path/to/export reference.json "$REFERENCE_SHA256" citations.json
python3 -B -m unittest -v test_citations
```

The corpus digest follows [the original framing](../src/corpus.rs) on the
64-bit platform in [the manifest](../MANIFEST.md). In sorted relative path
order, hash each UTF-8 POSIX path, NUL, unsigned 64-bit little-endian byte
length, NUL and raw file bytes. All files participate, including binary assets.
An unreadable file or invalid path stops the check.

Prepare `reference.json` independently of the arms. Record the SHA-256 of
its exact bytes in the pre-registration and supply that value as
`REFERENCE_SHA256`. Use the printed corpus digest in place of the placeholder.
Include every file, with an explicit empty array for files without declarations.

```json
{"corpus_sha256":"<digest>","files":{"src/lib.rs":[{"line":2,"column":4,"symbol":"hello"}],"asset":[]}}
```

Lines and UTF-8 byte columns start at one. LF separates lines. For example,
the identifier in `fn hello() {}` starts at column four. The checker verifies
that each spelling occurs at its indexed position in the hashed bytes. The
independent reference producer must establish declaration semantics and
completeness. Record how it handled unsupported files or incomplete parses
before using a score. A missing file entry aborts the check.

The artifact adapter supplies `citations.json` with the digest of the export
it read. Keep every occurrence in order, including repeats and malformed
citations. Supply a symbol spelling when the artifact gives one.

```json
{"corpus_sha256":"<digest>","citations":[{"file":"src/lib.rs","line":2,"symbol":"hello"},{"file":"src/lib.rs","line":3}]}
```

## Interpretation

A hit requires an exact file and declaration line, plus an exact symbol
spelling if supplied. Each occurrence counts once. The result gives all
three digests, the fraction sound, its numerator and denominator, and each
loss with a one-based occurrence number and reason. Empty batches return a
null fraction with reason `no_citations`. Input or pin failures exit nonzero.
The checker cannot establish that an adapter extracted all citations or that
the surrounding narrative is true. It grants no planning or approval authority.
