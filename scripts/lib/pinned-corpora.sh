# shellcheck shell=bash
# The revisions of this repository that the corpora of benches/ are read at. Sourced by ci_unit.sh, whose tests check
# the labels against them, and by ci_e2e.sh, which scores the server on them. Both start at the top of the checkout.

# Each is a commit of `main`, and without it the test and the benchmark fail (ADR-0066). The jobs of the CI that read
# them have the whole history, and ask nobody here: the checkout keeps no credential, and the steps that run the tests
# have none (ADR-0062, point 21). A checkout that holds the tested commit alone fetches them, by their commit, as each
# command that asks a service does (scripts/ci_silence.py), and with the limits of scripts/ci_merged_commit.sh.
pinned_corpora() {
  local revision
  sed -n 's/^git_rev = "\([0-9a-f]\{40\}\)"$/\1/p' benches/corpora/*/corpus.toml | sort -u | while read -r revision; do
    git cat-file -e "$revision^{commit}" 2> /dev/null \
      || python3 -I scripts/ci_start.py scripts/ci_silence.py \
        git -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60 fetch --quiet --depth 1 origin "$revision"
  done
}
