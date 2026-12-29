"""The tags of a release go on the commit that was tested, and the programs that put them there are those of main.

The steps of the job `tag` run here as the two pipelines have them (scripts/ci_release_tags.py, ADR-0061 point 8 and
ADR-0062 point 14)."""

import base64
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from silence_played import ASK, COMMIT, PIPELINES, PROGRAM, Plays, shell, step_of  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
# The step of the job that asks GitHub for its keys and for the commit, and what the job is given.
FETCHES = "Fetch the tested commit into a bare repository"
PUBLISHES = "scripts/ci_release_tags.py"
GIVEN = {PUBLISHES, *(f"scripts/{name}" for name in PROGRAM)}


class TheJobThatTags(Plays):
    """It has the key that writes tags, so it checks out no script. The job before it gives it its programs."""

    def given(self, name, checkout=ROOT):
        """What the job that admits the commit hands over, from this checkout."""
        output = self.place / "handed"
        output.write_text("another=output\n")
        run = step_of(f"workflows/{name}.yml", "admission", "programs")
        env = {**os.environ, "GITHUB_OUTPUT": str(output)}
        subprocess.run(shell(run), cwd=checkout, env=env, check=True, capture_output=True)
        # To the runner, one more line would be another output, or none at all.
        [_, line] = output.read_text().splitlines()
        self.assertEqual(line[:9], "programs=")
        return line[9:]

    def test_it_is_given_its_programs_by_value(self):
        for name in PIPELINES:
            jobs = yaml.safe_load((WORKFLOWS / f"{name}.yml").read_text())["jobs"]
            self.assertEqual(jobs["admission"]["outputs"], {"programs": "${{ steps.programs.outputs.programs }}"})
            # They are main's: the tested commit has none that runs beside the key.
            self.assertEqual(jobs["admission"]["steps"][0]["with"]["ref"], "refs/heads/main")
            [step] = [step for step in jobs["tag"]["steps"] if step.get("name") == FETCHES]
            self.assertEqual(step["env"]["PROGRAMS"], "${{ needs.admission.outputs.programs }}")
            self.assertFalse([step for step in jobs["tag"]["steps"] if "checkout" in step.get("uses", "")])
            value = self.given(name)
            # source: https://github.com/torvalds/linux, include/uapi/linux/binfmts.h, MAX_ARG_STRLEN: 32 pages, the
            # longest variable that a program can be started with
            self.assertLess(len(value), 32 * os.sysconf("SC_PAGE_SIZE"))
            packed = tarfile.open(fileobj=io.BytesIO(base64.b64decode(value, validate=True)))
            files = {one.name: packed.extractfile(one).read() for one in packed}
            self.assertEqual(files, {path: (ROOT / path).read_bytes() for path in GIVEN})
            # Less than that is not handed over: the job fails, and the tags wait for it.
            for missing in GIVEN:
                with self.subTest(name, missing=missing), tempfile.TemporaryDirectory() as checkout:
                    shutil.copytree(ROOT / "scripts", Path(checkout, "scripts"), ignore=lambda *_: ["tests"])
                    Path(checkout, missing).unlink()
                    with self.assertRaises(subprocess.CalledProcessError):
                        self.given(name, checkout)

    def test_a_silence_of_the_keys_or_of_the_fetch_is_said(self):
        meta = 'gh api meta --jq .ssh_keys[] | "github.com " + .'
        there = "git -C <place>/temp/release-repo"
        fetch, kind = f"{there} fetch --quiet --depth=1 origin {COMMIT}", f"{there} cat-file -t {COMMIT}"
        calls = [
            ASK + meta,
            "git init --quiet --bare <place>/temp/release-repo",
            f"{there} remote add origin git@github.com:o/r.git",
            ASK + fetch,
            kind,
        ]
        does = {meta: "echo github.com ssh-ed25519 AAAA", kind: "echo commit"}
        for name in PIPELINES:
            run = step_of(f"workflows/{name}.yml", "tag", FETCHES)
            env = {"PROGRAMS": self.given(name), "TESTED_SHA": COMMIT, "SSH_KEY": "k", "GITHUB_REPOSITORY": "o/r"}
            self.holds(shell(run), calls, does, **env)


class TheTagsOfARelease(Plays):
    """The two steps of that job as one attempt, with the real git, and a server that ssh would reach."""

    TAGS = ("engine-v1.2.3", "v1.2.3")
    KEY = "<place>/temp/release-key"
    SSH = f"ssh -i {KEY}/id -o IdentitiesOnly=yes -o UserKnownHostsFile={KEY}/known_hosts -o StrictHostKeyChecking=yes"
    FETCH, LIST, PUSH, LIST_AGAIN = range(1, 5)
    # source: OpenSSH 9.6, sshconnect.c, packet.c and clientloop.c, and what GitHub writes for a key without a right
    SILENCES = (
        "ssh: connect to host github.com port 22: Connection timed out",
        "ssh: connect to host github.com port 22: Network is unreachable",
        "Connection closed by 140.82.121.4 port 22",
        "client_loop: send disconnect: Broken pipe",
    )
    REFUSALS = (
        "git@github.com: Permission denied (publickey).",
        "No ED25519 host key is known for github.com and you have requested strict checking.\n"
        "Host key verification failed.",
        "ERROR: Repository not found.",
    )

    def setUp(self):
        super().setUp()
        self.server = self.place / "server/o/r.git"
        self.git("init", "--quiet", "--bare", str(self.server))
        self.old, self.commit = (self.commit_of(message) for message in ("older", "tested"))
        # A commit of GitHub is on a branch.
        self.git("update-ref", "refs/heads/main", self.commit)
        (self.place / "says").mkdir()
        packed = subprocess.run(["tar", "-cz", *GIVEN], cwd=ROOT, capture_output=True, check=True)
        self.programs = base64.b64encode(packed.stdout).decode()

    def git(self, *arguments):
        user = ("-c", "user.name=a", "-c", "user.email=a", "-c", "init.defaultBranch=main")
        folder = () if arguments[0] == "init" else ("-C", str(self.server))
        done = subprocess.run(["git", *user, *folder, *arguments], capture_output=True, text=True, check=True)
        return done.stdout.strip()

    def commit_of(self, message):
        """A commit with a program of its own under the name of the one that publishes. Nothing here starts it."""
        other = self.place / "other.py"
        other.write_text('raise SystemExit("a program of the tested commit ran beside the key")\n')
        self.git("update-index", "--add", "--cacheinfo", f"100644,{self.git('hash-object', '-w', other)},{PUBLISHES}")
        return self.git("commit-tree", "-m", message, self.git("write-tree"))

    def tags(self):
        """The tags of the server, with the commit and the message of each."""
        rows = self.git("for-each-ref", "--format=%(refname:short) %(*objectname) %(contents:subject)", "refs/tags")
        return {tag: (commit, says) for tag, commit, says in (row.split(" ", 2) for row in rows.splitlines())}

    def answers(self, name, body):
        """What the server does with a push: a hook of git."""
        hook = self.server / "hooks" / name
        hook.write_text(f"#!/bin/sh\n{body}\n")
        hook.chmod(0o755)
        return hook

    def attempt(self, *says, between=":", tags=TAGS):
        """The exit code of the job on a new machine, whether it says that nobody answered, how many calls of ssh it
        made, and what it wrote. `says`: a call of ssh by its number, and the text with which it fails."""
        for told in (self.place / "says").iterdir():
            told.unlink()
        for number, text in says:
            (self.place / f"says/{number}").write_text(f"{text}\n")
        fails = f"told={self.place}/says/$(grep -c ^ssh {self.played.log})"
        fails = f'{fails}; [ ! -f "$told" ] || {{ cat "$told" >&2; exit 255; }}; git'
        fetch = f"{self.SSH} -o SendEnv=GIT_PROTOCOL git@github.com git-upload-pack 'o/r.git'"
        push = f"{self.SSH} git@github.com git-receive-pack 'o/r.git'"
        known = {fetch: f"{fails} upload-pack {self.server}", push: f"{fails} receive-pack {self.server}"}
        known['gh api meta --jq .ssh_keys[] | "github.com " + .'] = "echo github.com ssh-ed25519 AAAA"
        # A step has the variables that the one before it wrote, and starts in the folder that it names.
        between = f'export "$(< "$GITHUB_ENV")"; cd "$RUNNER_TEMP/release-repo"; {between}'
        steps = [step_of("workflows/pipeline.yml", "tag", name) for name in (FETCHES, "publish")]
        first, second = (f'{" ".join(shell("")[:-1])} "${name}"' for name in ("FIRST", "SECOND"))
        env = {"FIRST": steps[0], "SECOND": steps[1]}
        env |= {"PROGRAMS": self.programs, "TESTED_SHA": self.commit, "RELEASE_TAGS": json.dumps(tags)}
        env |= {"SSH_KEY": "k", "GITHUB_REPOSITORY": "o/r", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
        code, said, calls, why = self.played.run(shell(f"{first}; {between}; {second}"), known, **env)
        return code, said, len([call for call in calls if call.startswith("ssh ")]), why

    def summary(self):
        return (self.played.temp / "STEP_SUMMARY").read_text().splitlines()

    def published(self):
        self.assertEqual(self.tags(), {tag: (self.commit, f"Release {tag}") for tag in self.TAGS})

    def test_the_two_steps_are_the_same_in_the_two_workflows(self):
        jobs = [yaml.safe_load((WORKFLOWS / f"{name}.yml").read_text())["jobs"]["tag"] for name in PIPELINES]
        self.assertEqual(jobs[0]["steps"], jobs[1]["steps"])
        [step] = [step for step in jobs[0]["steps"] if step.get("id") == "publish"]
        self.assertEqual(step["working-directory"], "${{ runner.temp }}/release-repo")

    def test_a_second_attempt_finds_what_the_first_one_did(self):
        code, said, asked, why = self.attempt()
        self.assertEqual((code, said, asked), (0, False, self.PUSH), why)
        self.assertEqual(self.summary(), [f"Published {tag} at {self.commit}" for tag in self.TAGS])
        self.published()
        before = self.git("for-each-ref")
        code, said, asked, why = self.attempt()
        self.assertEqual((code, said, asked), (0, False, self.LIST), why)
        self.assertEqual(self.summary(), [f"Existing {tag}: target preserved" for tag in self.TAGS])
        self.assertEqual(self.git("for-each-ref"), before)

    def test_a_tag_of_another_commit(self):
        """A version that did not change has the tag of an older commit, and keeps it."""
        self.git("tag", "-a", "-m", "older", self.TAGS[0], self.old)
        elsewhere = f"git fetch --quiet {self.server} {self.old}; git tag {self.TAGS[1]} {self.old}"
        # One of this machine that no server has says that what is to be tagged is not known. Nothing is pushed.
        code, said, asked, why = self.attempt(between=elsewhere)
        self.assertEqual((code, said, asked), (1, False, self.LIST), why)
        self.assertIn(f"Local unpublished tag points elsewhere: {self.TAGS[1]}", why)
        self.assertEqual(self.attempt()[:2], (0, False))
        there, made = self.TAGS
        self.assertEqual(self.tags(), {there: (self.old, "older"), made: (self.commit, f"Release {made}")})
        said = [f"Published {self.TAGS[1]} at {self.commit}", f"Existing {self.TAGS[0]}: target preserved"]
        self.assertEqual(self.summary(), said)

    def test_tags_that_git_or_the_plan_cannot_hold_publish_nothing(self):
        for tags in ([], ["a b"], ["v1", "v1"], ["v1", "v1/x"], [""], [1], "v1"):
            with self.subTest(tags):
                code, said, asked, why = self.attempt(tags=tags)
                self.assertEqual((code, said, asked, self.tags()), (1, False, self.FETCH, {}), why)
                self.assertFalse((self.played.temp / "STEP_SUMMARY").exists())

    def test_each_question_that_got_no_answer_is_asked_by_the_next_attempt(self):
        for number in (self.FETCH, self.LIST, self.PUSH):
            for text in self.SILENCES:
                with self.subTest(number, says=text):
                    code, said, asked, why = self.attempt((number, text))
                    after = self.LIST_AGAIN if number == self.PUSH else number
                    self.assertEqual((code != 0, said, asked, self.tags()), (True, True, after, {}), why)
                    self.assertIn(text, why)
            for text in self.REFUSALS:
                with self.subTest(number, says=text):
                    code, said, _, why = self.attempt((number, text))
                    self.assertEqual((code != 0, said, self.tags()), (True, False, {}), why)
                    self.assertIn(text, why)
        self.assertEqual(self.attempt()[0], 0)
        self.published()

    def test_a_push_that_failed_and_a_question_after_it_that_failed_too(self):
        """Both are written. Nobody answered only when nobody answered either."""
        silence, refusal = self.SILENCES[0], self.REFUSALS[0]
        for pushed, listed, silent in (
            (silence, silence, True),
            (silence, self.REFUSALS[1], False),
            (refusal, silence, False),
            (refusal, self.REFUSALS[2], False),
        ):
            with self.subTest(pushed=pushed, listed=listed):
                code, said, asked, why = self.attempt((self.PUSH, pushed), (self.LIST_AGAIN, listed))
                self.assertEqual((code, said, asked, self.tags()), (1, silent, self.LIST_AGAIN, {}), why)
                self.assertLess(-1, why.find(pushed))
                self.assertLess(why.find(pushed), why.rfind(listed))

    def test_a_push_that_a_rule_refused_is_said_when_nobody_answers_after_it(self):
        rule = "GH013: Repository rule violations found for refs/tags/v1.2.3."
        self.answers("pre-receive", f"echo 'error: {rule}' >&2; exit 1")
        for silence in self.SILENCES:
            with self.subTest(silence):
                code, said, asked, why = self.attempt((self.LIST_AGAIN, silence))
                self.assertEqual((code, said, asked, self.tags()), (1, False, self.LIST_AGAIN, {}), why)
                self.assertIn(f"remote: error: {rule}", why)

    def test_a_push_that_the_server_received_and_did_not_record(self):
        # source: descope/pulumi-descope#311 and coc-plugin/coc-vscode-loader#319, and the rules of a repository:
        # https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets
        for text, silent in (
            ("Internal Server Error", True),
            ("fatal error in commit_refs", True),
            ("error: GH013: Repository rule violations found for refs/tags/v1.2.3.", False),
        ):
            with self.subTest(text):
                hook = self.answers("pre-receive", f"echo '{text}' >&2; exit 1")
                code, said, asked, why = self.attempt()
                self.assertEqual((code, said, asked, self.tags()), (1, silent, self.LIST_AGAIN, {}), why)
                self.assertIn(f"remote: {text}", why)
                hook.unlink()
        self.assertEqual(self.attempt()[0], 0)
        self.published()

    def test_a_push_that_was_recorded_and_whose_answer_was_lost(self):
        """The server ends once the tags are there, and before it says so."""
        hook = self.answers("reference-transaction", '[ "$1" != committed ] || kill -9 "$PPID"')
        code, said, asked, why = self.attempt((self.LIST_AGAIN, self.SILENCES[0]))
        self.assertEqual((code, said, asked), (1, True, self.LIST_AGAIN), why)
        self.published()
        hook.unlink()
        self.assertEqual(self.attempt()[:3], (0, False, self.LIST))
        # The same attempt sees them when the server answers it again.
        self.git("tag", "--delete", *self.TAGS)
        self.answers("reference-transaction", '[ "$1" != committed ] || kill -9 "$PPID"')
        code, said, asked, why = self.attempt()
        self.assertEqual((code, said, asked), (0, False, self.LIST_AGAIN), why)
        self.published()


if __name__ == "__main__":
    unittest.main()
