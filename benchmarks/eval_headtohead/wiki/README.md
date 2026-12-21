# Offline wiki checks for issue #197

These utilities read frozen inputs and print JSON. They launch no evaluation
arms and write no result files. The benchmark still needs a committed
pre-registration before any arm runs. Arm A also depends on
[Cortex #357](https://github.com/cdeust/Cortex/issues/357). The examples
below specify file formats only.

## Citation inputs and commands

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

### Interpretation

A hit requires an exact file and declaration line, plus an exact symbol
spelling if supplied. Each occurrence counts once. The result gives all
three digests, the fraction sound, its numerator and denominator, and each
loss with a one-based occurrence number and reason. Empty batches return a
null fraction with reason `no_citations`. Input or pin failures exit nonzero.
The checker cannot establish that an adapter extracted all citations or that
the surrounding narrative is true. It grants no planning or approval authority.

## Canonical wiki coverage

Use the [Cortex audit](https://github.com/cdeust/Cortex/blob/7ad6f4a1ebcee465976da84989b1ce54d7fb50ae/mcp_server/core/wiki_coverage.py)
in a standalone Python process. Supply a trusted Cortex source checkout via
`PYTHONPATH`. Never load executable code from the measured export or artifacts.
The scorer checks the imported rubric's SHA-256 for version drift. That check
assumes a trusted interpreter, import path and dependencies. The CLI binds the
Cortex filesystem providers to the byte sizes computed when hashing the frozen
files and never reads a live wiki.

```sh
PYTHONPATH="$CORTEX" python3 -B -m unittest -v test_citations test_wiki_scopes
PYTHONPATH="$CORTEX" python3 -B wiki_scopes.py /path/to/export /path/to/artifacts manifest.json
```

Give the artifact root exactly three subdirectories named `A`, `B` and `D`.
Each must contain the entire corresponding narrative output with its original
relative paths, including ancillary files. Keep this root, the source export and
the manifest separate. Use the same `citations.py pin` command for the source
and each individual artifact directory. Retain the manifest and original
outputs for replay. A minimal manifest has this shape.

```json
{"domain":"demo","corpus_sha256":"<source digest>","artifacts":{"A":"<digest>","B":"<digest>","C":null,"D":"<digest>"}}
```

Freeze one domain per corpus before measurement. Score all 42 scopes for
each narrative output using `audit_domain(max_age_days=None)` so that
filesystem timestamps cannot change a replay. Cortex's size, path and
anchor rules apply equally to A, B and D. A flat report that matches no
scope gets zero and all 42 losses. A missing output is an input error.
Keep C present as an explicit null with reason `no_narrative_artifact`.
The retrieval control participates only in other dimensions.

Each result lists every covered scope with its anchor and substantive page
count, every missed scope in canonical order, and the corpus, rubric,
manifest and artifact digests. The CLI rejects omitted arms, unknown
manifest fields, changed pins and partial scope sets. It cannot establish
whether an upstream adapter omitted an artifact before pinning or whether
its content is correct. The score measures structural coverage. This utility
does not grade retrieval or select competitors, versions, corpora or questions.
