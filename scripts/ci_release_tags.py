"""Publish validated package versions without overwriting an existing tag.

    RELEASE_TAGS='["v1.2.3"]' TESTED_SHA=<commit> python3 -I scripts/ci_start.py scripts/ci_release_tags.py

The job `tag` of pipeline.yml and that of pipeline-post-merge.yml start it in a bare repository that has the commit and
the origin to push to. That job holds a deploy key, so it has no checkout: the job before it gives it this file and
those that it loads, from main, as a value.

Source: tasks/package-release-tags.md of zetetic-team-subagents; git-scm.com/docs/git-push (--atomic).
Concurrent overlap is retried only after the pending set strictly shrinks. What a command of git writes of its errors
is printed when it stopped the job, and the line of a silence with it: the next attempt finds the tags that this one
pushed. A push that was refused is said, whatever became of the question after it.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

from ci_github import SILENCE

# How a command that asks GitHub is started.
ASKS = (sys.executable, "-I", *(str(Path(__file__).with_name(name)) for name in ("ci_start.py", "ci_silence.py")))


def git(*args, check=True, start=()):
    return subprocess.run([*start, "git", *args], text=True, capture_output=True, check=check)


def validate(tags, sha):
    if not isinstance(sha, str) or re.fullmatch(r"[0-9a-f]{40}", sha) is None:
        raise ValueError("Release target must be a full commit SHA")
    if git("cat-file", "-t", sha).stdout.strip() != "commit":
        raise ValueError("Release target must name a commit object")
    if (
        not isinstance(tags, list)
        or not tags
        or any(not isinstance(t, str) or not t for t in tags)
    ):
        raise ValueError("release_tags must be a nonempty list of tag names")
    if len(set(tags)) != len(tags):
        raise ValueError("duplicate release tags")
    for tag in tags:
        git("check-ref-format", "refs/tags/" + tag)
        if any(other != tag and other.startswith(tag + "/") for other in tags):
            raise ValueError("conflicting release tag refs")


def remote_existing(tags):
    refs = {"refs/tags/" + tag: tag for tag in tags}
    output = git("ls-remote", "--refs", "origin", *refs, start=ASKS).stdout
    return {
        refs[line.split()[1]]
        for line in output.splitlines()
        if len(line.split()) == 2 and line.split()[1] in refs
    }


def prepare_local(tags, sha):
    for tag in tags:
        ref = "refs/tags/" + tag
        found = git("show-ref", "--verify", "--quiet", ref, check=False)
        if found.returncode == 0:
            if git("rev-parse", ref + "^{}").stdout.strip() != sha:
                raise ValueError("Local unpublished tag points elsewhere: " + tag)
        elif found.returncode == 1:
            git(
                "-c",
                "user.name=github-actions[bot]",
                "-c",
                "user.email=41898282+github-actions[bot]@users.noreply.github.com",
                "tag",
                "-a",
                "-m",
                "Release " + tag,
                "--",
                tag,
                sha,
            )
        else:
            raise subprocess.CalledProcessError(
                found.returncode, found.args, stderr=found.stderr
            )


def both(*errors):
    """What two commands wrote of their errors, with the line of a silence only when neither was refused."""
    said = "".join(text.replace(SILENCE + "\n", "") for text in errors)
    return said + SILENCE if all(SILENCE in text.splitlines() for text in errors) else said


def recorded(tags, result):
    """The tags that the server has after a push that failed. When it does not say, the push failed for good."""
    try:
        return remote_existing(tags)
    except subprocess.CalledProcessError as asked:
        raise subprocess.CalledProcessError(
            result.returncode, result.args, stderr=both(result.stderr, asked.stderr)
        )


def publish(tags, sha):
    existing = remote_existing(tags)
    pending = set(tags) - existing
    while pending:
        prepare_local(sorted(pending), sha)
        refs = [f"refs/tags/{tag}:refs/tags/{tag}" for tag in sorted(pending)]
        result = git("push", "--atomic", "origin", *refs, check=False, start=ASKS)
        if result.returncode == 0:
            return sorted(pending), sorted(existing)
        remaining = pending - recorded(sorted(pending), result)
        if not remaining < pending:
            raise subprocess.CalledProcessError(
                result.returncode, result.args, stderr=result.stderr
            )
        existing.update(pending - remaining)
        pending = remaining
    return [], sorted(existing)


def main():
    try:
        tags = json.loads(os.environ["RELEASE_TAGS"])
        sha = os.environ["TESTED_SHA"]
        validate(tags, sha)
        published, existing = publish(tags, sha)
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as exc:
        print(getattr(exc, "stderr", None) or str(exc), file=sys.stderr)
        return 1
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a", encoding="utf-8") as out:
        for tag in published:
            out.write(f"Published {tag} at {sha}\n")
        for tag in existing:
            out.write(f"Existing {tag}: target preserved\n")
    return 0
