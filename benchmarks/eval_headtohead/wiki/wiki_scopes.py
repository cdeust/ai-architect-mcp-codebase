"""Score the complete wiki dimension of issue #197 offline against Cortex."""

import argparse
import hashlib
import json
from pathlib import Path
import stat

from citations import relative, snapshot, unique


# cdeust/Cortex 7ad6f4a1ebcee465976da84989b1ce54d7fb50ae
# mcp_server/core/wiki_coverage.py, ADR-0297. See README for the dependency.
RUBRIC_SHA256 = "6367d919f0ee3c0123e5835252f207d8f1f2e86ebc82e1f276e816fd126f792f"
NARRATIVE = ("A", "B", "D")


def trusted_rubric():
    # The installed Cortex package is trusted code. This check is for version
    # drift. Never add an artifact or a corpus directory to the import path.
    from mcp_server.core import wiki_coverage

    if hashlib.sha256(Path(wiki_coverage.__file__).read_bytes()).hexdigest() != RUBRIC_SHA256:
        raise ValueError("Cortex rubric digest mismatch")
    return wiki_coverage


def forbidden_scan(*args):
    raise ValueError("unexpected filesystem request from rubric")


def audit(rubric, domain, sizes):
    """The CLI owns the Cortex filesystem seam for the lifetime of this process."""
    # Match Cortex infrastructure/wiki_coverage_fs.py. Only direct .md children
    # count towards page totals. Never reopen paths after checking their pins.
    pages = {}
    for path, size in sizes.items():
        parent, _, name = path.rpartition("/")
        if name.endswith(".md"):
            pages.setdefault(parent, {})[name] = size

    def stat_page(_root, rel):
        # Use the POSIX epoch for the required mtime. Age checks are disabled.
        return (sizes[rel], 0.0) if rel in sizes else None

    rubric.configure_wiki_coverage_filesystem(
        stat_page=stat_page,
        markdown_file_sizes=lambda path: pages.get(path.removeprefix("./"), {}),
        domain_kind_membership=forbidden_scan,
        walk_source_files=forbidden_scan,
        walk_markdown_contents=forbidden_scan,
    )
    return rubric.audit_domain(".", domain, max_age_days=None)


def score_arm(rubric, root, domain, arm, pin):
    sizes = {}
    digest, _ = snapshot(root / arm, sizes=sizes)
    if digest != pin:
        raise ValueError(f"artifact digest mismatch for {arm}")
    coverage = audit(rubric, domain, sizes)
    if tuple(item.scope for item in coverage.scopes) != rubric.SCOPES:
        raise ValueError("incomplete scope audit")
    covered = {item.scope.name: {"anchor_page": item.anchor_page, "page_count": item.page_count}
               for item in coverage.scopes if item.covered}
    return {"artifact_sha256": digest, "total": len(coverage.scopes), "covered": covered,
            "losses": [item.scope.name for item in rubric.domain_coverage_missing_scopes(coverage)],
            "wiki_coverage": rubric.domain_coverage_coverage_ratio(coverage)}


def report(source, root, raw):
    manifest = json.loads(raw, object_pairs_hook=unique)
    if not isinstance(manifest, dict) or set(manifest) != {"corpus_sha256", "artifacts", "domain"}:
        raise ValueError("invalid manifest")
    domain, pins = manifest["domain"], manifest["artifacts"]
    if not relative(domain) or "/" in domain or not domain.strip():
        raise ValueError("invalid domain")
    if not isinstance(pins, dict) or set(pins) != {*NARRATIVE, "C"}:
        raise ValueError("expected A, B, C and D")
    if pins["C"] is not None:
        raise ValueError("C must be null")
    if not stat.S_ISDIR(root.lstat().st_mode) or {p.name for p in root.iterdir()} != set(NARRATIVE):
        raise ValueError("expected artifact directories A, B and D only")
    corpus, _ = snapshot(source)
    if corpus != manifest["corpus_sha256"]:
        raise ValueError("corpus digest mismatch")
    rubric = trusted_rubric()
    arms = {arm: score_arm(rubric, root, domain, arm, pins[arm]) for arm in NARRATIVE}
    arms["C"] = {"wiki_coverage": None, "reason": "no_narrative_artifact"}
    return {"corpus_sha256": corpus, "domain": domain, "manifest_sha256": hashlib.sha256(raw).hexdigest(),
            "rubric_sha256": RUBRIC_SHA256, "scopes": [s.name for s in rubric.SCOPES], "arms": arms}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("artifacts", type=Path)
    parser.add_argument("manifest", type=Path)
    args = parser.parse_args()
    try:
        result = report(args.source, args.artifacts, args.manifest.read_bytes())
        print(json.dumps(result, sort_keys=True, allow_nan=False))
    except (ImportError, OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
