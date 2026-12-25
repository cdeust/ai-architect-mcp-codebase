#!/usr/bin/env bash
# The `regression` stage of ci.json: every check that needs no compiled crate.
# Most ran before only in ci.yml, which did not gate the merge (ADR-0057), and
# the marketplace-pin tests only in marketplace-pins.yml, which does not either,
# and cargo audit and cargo deny only in supply-chain-audit.yml (ADR-0058); here
# a red result stops the Pipeline. The proof of the decision tables is a job of
# its own (.github/workflows/rattle-proof.yml, ADR-0062); that the server has the
# proved text is read here. The graph_accuracy gate runs inside `unit`, so a
# second run compiled the whole dependency tree again for a 14 s test. This stage
# runs beside `unit`, not after it (ADR-0061).
set -euo pipefail

# What decides a merge and what follows it: the reviews, the resolver, the admission.
merge_tests() {
  python3 -m unittest discover -s scripts/tests -p 'test_ci_review*.py'
  python3 -m unittest discover -s scripts/tests -p 'test_ci_low_risk*.py'
  python3 -m unittest discover -s scripts/tests -p test_ci_resolver_closes_issues.py
  python3 -m unittest discover -s scripts/tests -p test_ci_held_merge_is_not_a_failure.py
  python3 -m unittest discover -s scripts/tests -p test_ci_proved_together.py
  python3 -m unittest discover -s scripts/tests -p test_ci_judges.py
  python3 -m unittest discover -s scripts/tests -p test_ci_start.py
  python3 -m unittest discover -s scripts/tests -p test_ci_admission.py
  python3 -m unittest discover -s scripts/tests -p test_ci_merge_receipt.py
  python3 -m unittest discover -s scripts/tests -p test_ci_earlier_attempts.py
  python3 -m unittest discover -s scripts/tests -p test_ci_merged_commit.py
}

# The jobs of the Pipeline, the proof, and a job that starts again.
pipeline_tests() {
  python3 -m unittest discover -s scripts/tests -p test_ci_platform_selection.py
  python3 -m unittest discover -s scripts/tests -p test_ci_decisions.py
  python3 -m unittest discover -s scripts/tests -p test_ci_docs_paths_contract.py
  python3 -m unittest discover -s scripts/tests -p test_ci_coverage.py
  python3 -m unittest discover -s scripts/tests -p test_ci_release_tags.py
  python3 -m unittest discover -s scripts/tests -p test_no_main_comparison_guard.py
  python3 -m unittest discover -s scripts/tests -p test_check_index_cost.py
  python3 -m unittest discover -s scripts/tests -p test_check_file_lengths.py
  python3 -m unittest discover -s scripts/tests -p test_codebase_diagrams.py
  python3 -m unittest discover -s scripts/tests -p 'test_diagram_*.py'
  python3 -m unittest discover -s scripts/tests -p test_ci_environment.py
  python3 -m unittest discover -s scripts/tests -p test_ci_stages.py
  python3 -m unittest discover -s scripts/tests -p test_ci_rattle.py
  python3 -m unittest discover -s scripts/tests -p test_proof_record.py
  python3 -m unittest discover -s scripts/tests -p test_rattle_workflows.py
  python3 -m unittest discover -s scripts/tests -p test_decision_surface.py
  python3 -m unittest discover -s scripts/tests -p test_rust_facts.py
  python3 -m unittest discover -s scripts/tests -p test_rattle_toolchain.py
  python3 -m unittest discover -s scripts/tests -p test_release_publication.py
  python3 -m unittest discover -s scripts/tests -p 'test_ci_job_retry*.py'
  python3 -m unittest discover -s scripts/tests -p test_ci_job_log.py
  python3 -m unittest discover -s scripts/tests -p test_ci_job_cancelled.py
  python3 -m unittest discover -s scripts/tests -p test_ci_newer_run.py
  python3 -m unittest discover -s scripts/tests -p test_ci_session_failure.py
  python3 -m unittest discover -s scripts/tests -p 'test_ci_no_answer*.py'
  python3 -m unittest discover -s scripts/tests -p test_ci_evidence_of_a_silence.py
  python3 -m unittest discover -s scripts/tests -p test_ci_failure_in_a_pipe.py
  python3 -m unittest discover -s scripts/tests -p test_ci_tested_binary.py
  python3 -m unittest discover -s scripts/tests -p test_ci_unit.py
  python3 -m unittest discover -s scripts/tests -p test_ci_build_cache.py
}

# What is delivered: the proved text in the server, the plugin, a release, and what the documents claim.
delivery_tests() {
  python3 -m unittest discover -s scripts/tests -p test_proved_sources.py
  python3 -m unittest discover -s scripts/tests -p test_smoke_claude_plugin.py
  python3 -m unittest discover -s scripts/tests -p test_install_release_state.py
  python3 -m unittest discover -s scripts/tests -p test_check_sbom_identity.py
  python3 -m unittest discover -s scripts/tests -p test_verify_staged_release.py
  python3 -m unittest discover -s scripts/tests -p test_claude_bootstrap_platforms.py
  python3 -m unittest discover -s scripts/tests -p test_discovery_nudge_hooks.py
  # The marketplace-pin gate's logic, offline (its live check stays in
  # marketplace-pins.yml, which needs a token).
  python3 -m unittest discover -s scripts/tests -p 'test_check_marketplace_pins*.py'
  python3 -m unittest discover -s scripts/tests -p test_marketplace_pins_workflow.py
  # The doc-claims gate's own logic: `unit` runs the gate itself, on the README.
  python3 -m unittest \
    scripts/tests/test_check_doc_claims.py \
    scripts/tests/test_doc_claim_sources.py \
    scripts/tests/test_check_moved_fn_bodies.py \
    scripts/tests/test_bootstrap_pins.py \
    scripts/tests/test_smoke_binary.py
}

# The move proof of #352 run end to end on the fixture pair kept in the
# repository (issue #362): a pure move must pass, and a copy that drops a
# `#[should_panic]` and changes whitespace inside a string literal must fail.
move_proof() {
  local fixtures=scripts/tests/fixtures/moved_fn_bodies code=0
  python3 scripts/check_moved_fn_bodies.py \
    "dir:$fixtures/before" "dir:$fixtures/after" lib.rs lib_tests.rs
  python3 scripts/check_moved_fn_bodies.py \
    "dir:$fixtures/before" "dir:$fixtures/mutated" lib.rs lib_tests.rs || code=$?
  if [ "$code" -ne 1 ]; then
    echo "the mutated copy must exit 1 (bodies differ), got $code" >&2
    return 1
  fi
}

main() {
  # The local tree-SHA proof gate must stay removed. An `if`, not `a && b`:
  # under `set -e` a failing left side of `&&` does not stop the script.
  if [ -e scripts/gate.sh ] || [ -e scripts/gate.d ]; then
    echo "the local tree-SHA proof gate (scripts/gate.sh, scripts/gate.d) must stay removed" >&2
    return 1
  fi
  merge_tests
  pipeline_tests
  delivery_tests
  move_proof
  python3 scripts/sync_portable_skills.py --check
  # Claude's CLI is not on this runner: the identity fields are validated
  # deterministically here, and `install` runs the real CLI.
  python3 scripts/check_distribution_identity.py
  python3 scripts/test_plugin_bootstrap.py
  # cargo audit and cargo deny gate the merge here (ADR-0058): a low-risk
  # Dependabot update of Cargo.lock merges without a review, so this stage is
  # the only check between a vulnerable dependency and main.
  bash scripts/run-supply-chain-audit.sh
  # The loops that the server compiles are the proved text (ADR-0062). No record
  # of a proof speaks for these copies, so this runs each time.
  python3 -I scripts/proved_sources.py --check
  # A code file has 500 lines at most, an older one as well (CONTRIBUTING.md §4.1).
  python3 -I scripts/check_file_lengths.py
  # Every script of these folders: a list of names leaves out the next one.
  shellcheck -S warning -x bin/*.sh launch.sh scripts/*.sh scripts/lib/*.sh
  cargo fmt --all --check
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi
