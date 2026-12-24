# shellcheck shell=bash
# The revisions of this repository that the corpora of benches/ are read at. Sourced by ci_unit.sh, whose tests check
# the labels against them, and by ci_e2e.sh, which scores the server on them. Both start at the top of the checkout.

# A checkout holds the tested commit alone, so what a corpus names is fetched, by its commit. Without it the test and
# the benchmark fail (ADR-0066). In the CI a step of its own does it before them: the checkout keeps no credential, and
# a private repository gives the commit to the token of that step, which gh gives git (ADR-0062, point 21). A server
# that sends nothing for a minute ends the job, which starts again after a silence (scripts/ci_silence.py):
# scripts/ci_merged_commit.sh has the same limits.
pinned_corpora() {
  local revision
  sed -n 's/^git_rev = "\([0-9a-f]\{40\}\)"$/\1/p' benches/corpora/*/corpus.toml | sort -u | while read -r revision; do
    git cat-file -e "$revision^{commit}" 2> /dev/null \
      || python3 -I scripts/ci_start.py scripts/ci_silence.py \
        git -c 'credential.helper=!gh auth git-credential' -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60 \
        fetch --quiet --depth 1 origin "$revision"
  done
}
