#!/usr/bin/env bash
# Takes the merge that MERGE names into the checkout, from the history of main and from nowhere else (ADR-0062,
# point 21). GitHub gives the run that follows a merge the commit that main had before it, and the jobs of
# .github/workflows/pipeline-post-merge.yml test the merge. The checkout of the run has a commit of main; this adds the
# history of main to it, and no other. A commit that main does not have is then unknown to git, whoever names it.
set -euo pipefail

take() {
  [[ $MERGE =~ ^[0-9a-f]{40}$ ]] || { echo "::error::MERGE names no commit"; exit 1; }
  # source: scripts/ci_git.py, the same limits: git that receives nothing for a minute fails. After a silence the
  # job starts again (scripts/ci_silence.py).
  # The checkout keeps no credential. When the server asks for one, as it does for a private repository, gh gives git
  # the token of this step: no argument and no file has it, and the steps that run the tests are not given it.
  # source: https://cli.github.com/manual/gh_auth_setup-git, what that command sets.
  python3 -I scripts/ci_start.py scripts/ci_silence.py \
    git -c credential.helper= -c 'credential.helper=!gh auth git-credential' \
    -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60 \
    fetch --quiet --no-tags --unshallow origin refs/heads/main
  git checkout --quiet --detach "$MERGE"
}

# On one line, which bash reads whole: the checkout can replace this file while it runs.
take; exit
