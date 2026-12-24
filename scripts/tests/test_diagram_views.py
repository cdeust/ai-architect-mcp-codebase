"""Tests for the pictures of this repository: each is refused, or drawn again, once the code says something else.

Every rule that ties a picture to the code is seen refusing a broken copy here: a
module, a use, a tool, a language, a skill, a job, an event, a number, a test or a
sentence that changed on one side alone.
"""

from __future__ import annotations

import json
import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import codebase_diagrams as cd  # noqa: E402  (imports follow the path fix)
import diagram_answer as answer  # noqa: E402
import diagram_change as change  # noqa: E402
import diagram_inside as inside  # noqa: E402
import diagram_playbook as playbook  # noqa: E402
from diagram_sources import Refused  # noqa: E402

REPO = cd.Repo(cd.ROOT)
FLOWS = ".github/workflows"


class Views(unittest.TestCase):
    def edited(self, path: str, old: str, new: str) -> cd.Repo:
        text = REPO.read(path)
        self.assertIn(old, text, path)
        return REPO.overlay({path: text.replace(old, new, 1)})

    def said(self, view, edit) -> cd.Repo:
        """The repository with the words of a view changed by `edit`."""
        data = json.loads(REPO.read(view.DATA))
        edit(data)
        return REPO.overlay({view.DATA: json.dumps(data, ensure_ascii=False)})

    def refused(self, view, repo: cd.Repo, *reasons: str) -> None:
        with self.assertRaises(Refused) as raised:
            view.draw(repo)
        for reason in reasons:
            self.assertTrue(any(each.startswith(reason) for each in raised.exception.reasons), raised.exception.reasons)

    def drawn_again(self, view, repo: cd.Repo, added: str) -> None:
        """The picture is drawn with `added`, so the one that is committed is stale."""
        svg = view.draw(repo)[0][view.PICTURE]
        self.assertNotEqual(svg, REPO.read(view.PICTURE))
        self.assertIn(added, svg)
        self.assertNotIn(added, REPO.read(view.PICTURE))


class TheInsideFollowsTheModules(Views):
    LIB = "src/lib.rs"

    def test_a_new_module_is_refused_by_its_name_until_it_has_a_group(self) -> None:
        new = {self.LIB: REPO.read(self.LIB) + "\nmod new_module;\n", "src/new_module.rs": ""}
        self.refused(inside, REPO.overlay(new), "MODULE_WITHOUT_GROUP new_module: ")

    def test_a_module_that_is_gone_twice_or_shown_in_another_group_is_refused(self) -> None:
        def group(data: dict, name: str) -> dict:
            return next(each for each in data["groups"] if each["id"] == name)

        self.refused(
            inside, self.said(inside, lambda d: group(d, "graph")["modules"].update(gone="x")), "MODULE_GONE gone"
        )
        self.refused(
            inside, self.said(inside, lambda d: group(d, "graph")["modules"].update(parser="x")), "MODULE_TWICE parser"
        )
        self.refused(
            inside,
            self.said(inside, lambda d: group(d, "graph")["shown"].append("parser")),
            "MODULE_NOT_IN_GROUP graph:parser",
        )

    def test_a_new_use_between_groups_asks_for_a_new_drawing(self) -> None:
        path = "src/decisions/mod.rs"
        repo = REPO.overlay({path: REPO.read(path) + "\nuse crate::graph_store::GraphStore;\n"})
        before, after = (inside.read_inside(each) for each in (REPO, repo))
        at = next(index for index, group in enumerate(before.data["groups"]) if "decisions" in group["modules"])
        self.assertEqual([each.split(" ", 1)[1] for each in inside.group_uses(before, at)], ["Checks"])
        self.assertEqual([each.split(" ", 1)[1] for each in inside.group_uses(after, at)], ["Checks", "Graph"])
        self.assertNotEqual(inside.draw(repo)[0][inside.PICTURE], REPO.read(inside.PICTURE))

    def test_a_module_that_becomes_a_folder_changes_the_tree(self) -> None:
        text = REPO.read("src/bridge.rs")
        repo = REPO.overlay({"src/bridge.rs": None, "src/bridge/mod.rs": text})
        tree = "\n".join(inside.draw(repo)[1][0].lines)
        self.assertIn("── bridge/ ", tree)
        self.assertIn("── bridge.rs ", REPO.read("README.md"))

    def test_the_number_of_tables_is_that_of_the_folder(self) -> None:
        repo = REPO.overlay({"src/decisions/new_rule.tsv": "a\tb\n"})
        self.assertNotEqual(inside.draw(repo)[0][inside.PICTURE], REPO.read(inside.PICTURE))

    def test_the_tree_has_every_folder_that_git_holds(self) -> None:
        held = subprocess.run(
            ["git", "ls-files", "-z"], cwd=cd.ROOT, capture_output=True, text=True, check=True
        ).stdout.split("\0")
        folders = {path.split("/")[0] for path in held if "/" in path and not path.startswith(".")}
        self.assertEqual(set(json.loads(REPO.read(inside.DATA))["folders"]) | {"src"}, folders)


class TheAnswerFollowsTheServer(Views):
    def test_a_server_that_opens_a_connection_is_refused(self) -> None:
        repo = REPO.overlay(
            {"src/bridge.rs": REPO.read("src/bridge.rs") + "\nfn call() { std::net::TcpStream::connect(ADDRESS); }\n"}
        )
        self.refused(answer, repo, "NAME_NOT_EXPECTED src/bridge.rs:TcpStream")

    def test_a_connection_in_a_comment_or_a_test_is_none(self) -> None:
        aside = "\n// TcpStream\n#[cfg(test)]\nmod more_tests { use std::net::TcpStream; }\n"
        self.assertEqual(
            answer.draw(REPO.overlay({"src/bridge.rs": REPO.read("src/bridge.rs") + aside})), answer.draw(REPO)
        )

    def test_a_language_that_joins_is_drawn(self) -> None:
        self.drawn_again(
            answer, self.edited("src/parser/language.rs", "pub enum Language {", "pub enum Language {\n    Zig,"), "Zig"
        )

    def test_a_tool_that_joins_or_leaves_the_short_list_is_refused_until_its_words_follow(self) -> None:
        self.refused(
            answer, self.said(answer, lambda d: d["tools"].pop("get_impact")), "TOOL_WITHOUT_WORDS get_impact: "
        )
        self.refused(
            answer,
            self.said(answer, lambda d: d["tools"].update(new_tool="Is it new?")),
            "TOOL_WITHOUT_WORDS new_tool: ",
        )

    def test_a_bound_that_changes_in_the_code_is_drawn(self) -> None:
        self.drawn_again(
            answer,
            self.edited(
                "src/parser/mod.rs", "PARSE_TIMEOUT_MICROS: u64 = 5_000_000", "PARSE_TIMEOUT_MICROS: u64 = 9_000_000"
            ),
            "9 seconds",
        )

    def test_the_numbers_of_the_example_are_those_that_the_test_expects(self) -> None:
        path = "tests/code_context_stdio_354.rs"
        self.drawn_again(
            answer, self.edited(path, 'impact["callers_total"], 7', 'impact["callers_total"], 1234'), "1234"
        )

    def test_a_number_that_the_code_no_longer_writes_there_is_refused(self) -> None:
        self.refused(
            answer,
            self.edited("src/parser/mod.rs", "MAX_PARSE_BYTES: u64 = ", "MAX_PARSE_BYTES: u64 = max()+"),
            "FACT_MISSING_NUMBER facts.max_file",
        )
        self.refused(
            answer,
            self.edited(
                "src/parser/mod.rs", "PARSE_TIMEOUT_MICROS: u64 = 5_000_000", "PARSE_TIMEOUT_MICROS: u64 = 5_500_000"
            ),
            "FACT_NOT_IN_UNIT facts.max_time",
        )


class TheWordsStayTied(Views):
    """Rules that hold for every picture told in cards, seen on one of them."""

    def card(self, edit) -> cd.Repo:
        return self.said(answer, lambda data: edit(data["cards"][0]))

    def test_a_number_written_in_a_text_is_refused(self) -> None:
        for text in ("It reads 11 languages.", "It reads eleven languages."):
            self.refused(answer, self.card(lambda c, says=text: c.update(says=says)), "TEXT_WRITES_A_NUMBER files.says")

    def test_a_card_without_what_holds_it_is_refused(self) -> None:
        self.refused(answer, self.card(lambda c: c.update(holds=[])), "DATA_NOT_LIST files.holds")
        self.refused(answer, self.card(lambda c: c.pop("holds")), "DATA_BAD_SHAPE cards[0]")
        self.refused(answer, self.card(lambda c: c["holds"][0].pop("test")), "DATA_BAD_SHAPE files.holds[0]")

    def test_a_test_that_is_gone_or_is_no_test_any_more_is_refused(self) -> None:
        path, name = "src/indexer/walk/tests.rs", "fn a_file_at_any_depth_is_collected"
        self.refused(answer, REPO.overlay({path: None}), f"EVIDENCE_MISSING_FILE files.holds[0].test:{path}")
        self.refused(answer, self.edited(path, name, "fn another"), f"EVIDENCE_MISSING_NAME files.holds[0].test:{name}")
        text = REPO.read(path)
        start = text.rindex("#[test]", 0, text.index(name))
        self.refused(
            answer,
            REPO.overlay({path: text[:start] + text[start + len("#[test]") :]}),
            f"EVIDENCE_MISSING_NAME files.holds[0].test:{name}",
        )

    def test_a_name_that_only_a_comment_still_holds_is_refused(self) -> None:
        path = "src/indexer/walk/policy.rs"
        text = REPO.read(path).replace("DEPENDENCY_DIR_NAMES", "OTHER_NAMES") + "\n// DEPENDENCY_DIR_NAMES\n"
        self.refused(
            answer, REPO.overlay({path: text}), "EVIDENCE_MISSING_NAME files.holds[1].code:DEPENDENCY_DIR_NAMES"
        )

    def test_an_unknown_or_unused_fact_and_an_unknown_list_are_refused(self) -> None:
        self.refused(
            answer, self.card(lambda c: c.update(says="It reads {nothing}.")), "TEXT_UNKNOWN_FACT files.says:nothing"
        )
        unused = {"path": "src/parser/mod.rs", "after": "MAX_PARSE_BYTES: u64 = ", "unit": "MiB"}
        self.refused(answer, self.said(answer, lambda d: d["facts"].update(spare=unused)), "FACT_UNUSED facts.spare")
        self.refused(answer, self.card(lambda c: c.update(shows="nothing")), "LIST_UNKNOWN files:nothing")
        self.refused(
            answer, self.said(answer, lambda d: [c.pop("shows", None) for c in d["cards"]]), "LIST_NOT_SHOWN core_tools"
        )


class TheChangeFollowsTheWorkflows(Views):
    PIPELINE = f"{FLOWS}/pipeline.yml"

    def test_a_new_job_or_workflow_is_refused_by_its_name_until_it_has_a_step(self) -> None:
        job = "\n  brand-new:\n    runs-on: ubuntu-latest\n    steps:\n      - run: 'true'\n"
        self.refused(
            change,
            REPO.overlay({self.PIPELINE: REPO.read(self.PIPELINE) + job}),
            "JOB_WITHOUT_STEP pipeline.yml:brand-new: ",
        )
        self.refused(
            change, REPO.overlay({f"{FLOWS}/new.yml": f"on: push\njobs:{job}"}), "JOB_WITHOUT_STEP new.yml:brand-new: "
        )

    def test_a_job_that_is_gone_or_renamed_is_refused(self) -> None:
        self.refused(change, REPO.overlay({f"{FLOWS}/dco.yml": None}), "JOB_GONE dco.yml:dco")
        self.refused(
            change,
            self.edited(f"{FLOWS}/fuzz.yml", "\n  fuzz:", "\n  fuzzing:"),
            "JOB_WITHOUT_STEP fuzz.yml:fuzzing",
            "JOB_GONE fuzz.yml:fuzz",
        )

    def test_a_job_that_stands_in_two_steps_is_refused(self) -> None:
        self.refused(
            change,
            self.said(change, lambda d: d["runs"]["merge"][0]["jobs"].update({"dco.yml": ["dco"]})),
            "JOB_TWICE dco.yml:dco",
        )

    def test_a_workflow_that_no_longer_starts_there_is_refused(self) -> None:
        repo = self.edited(f"{FLOWS}/release.yml", "on:\n  push:\n    tags:", "on:\n  create:\n    tags:")
        self.refused(change, repo, "EVENT_GONE release.yml:push")

    def test_a_job_that_the_last_one_does_not_wait_for_is_refused(self) -> None:
        read = change.read_workflows(REPO)["pipeline.yml"].jobs["merge"].needs
        self.assertIn("e2e", read)
        text = REPO.read(self.PIPELINE)
        start = text.index("\n  merge:")
        line = next(each for each in text[start:].splitlines() if each.strip().startswith("needs:"))
        self.assertIn("e2e", line)
        without = text[:start] + text[start:].replace(line, line.replace(", e2e", "").replace("e2e, ", ""), 1)
        self.refused(change, REPO.overlay({self.PIPELINE: without}), "JOB_NOT_WAITED_FOR pipeline.yml:e2e")

    def test_a_system_that_leaves_is_drawn_and_one_without_a_name_is_refused(self) -> None:
        path = f"{FLOWS}/pipeline-post-merge.yml"
        whole = "os: [ubuntu-latest, macos-latest, windows-latest]"
        text = REPO.read(path)
        fewer = REPO.overlay({path: text.replace(whole, "os: [ubuntu-latest, macos-latest]")})
        svg = change.draw(fewer)[0][change.PICTURE]
        self.assertIn("Linux and macOS", svg)
        self.refused(
            change,
            REPO.overlay({path: text.replace(whole, "os: [ubuntu-latest, solaris]")}),
            "SYSTEM_WITHOUT_NAME pipeline-post-merge.yml:environment:solaris",
        )

    def test_a_schedule_and_a_floor_that_change_are_drawn(self) -> None:
        self.drawn_again(change, self.edited(self.PIPELINE, "coverage.xml --min 90", "coverage.xml --min 77"), "77 %")
        weekly = self.edited(f"{FLOWS}/rattle-record.yml", "*/2 * * *", "*/5 * * *")
        self.drawn_again(change, weekly, "Every 5 hours")

    def test_a_size_of_the_parts_that_changes_is_drawn(self) -> None:
        self.drawn_again(
            change, self.edited("scripts/ci_review_parts.py", "PART_BYTES = 512", "PART_BYTES = 256"), "256 KiB"
        )


class ThePlaybookFollowsWhatIsServed(Views):
    def test_a_practice_without_a_place_is_refused(self) -> None:
        def lose(key: str):
            def edit(data: dict) -> None:
                next(each for each in data["playbook"]["practices"] if key in each).pop(key)

            return edit

        self.refused(playbook, self.said(playbook, lose("outside")), "PRACTICE_NOT_PLACED Capture intent: ")
        self.refused(playbook, self.said(playbook, lose("cards")), "PRACTICE_NOT_PLACED Requirements & design: ")

    def test_a_card_of_no_practice_and_a_status_that_is_not_explained_are_refused(self) -> None:
        self.refused(playbook, self.said(playbook, lambda d: d["cards"].reverse()), "CARDS_NOT_OF_PRACTICES ")
        self.refused(
            playbook, self.said(playbook, lambda d: d["cards"][0].update(status="next")), "STATUS_UNKNOWN requirements"
        )
        self.refused(
            playbook, self.said(playbook, lambda d: d["cards"][0].pop("status")), "STATUS_UNKNOWN requirements"
        )
        self.refused(playbook, self.said(playbook, lambda d: d["legend"].pop()), "LEGEND_NOT_OF_STATUSES ")

    def test_a_skill_that_joins_or_leaves_is_refused_until_its_words_follow(self) -> None:
        self.refused(
            playbook,
            REPO.overlay({"skills/new-skill/SKILL.md": "---\nname: new-skill\n---\n"}),
            "SKILL_WITHOUT_WORDS new-skill: ",
        )
        self.refused(
            playbook, REPO.overlay({"skills/impact-analysis/SKILL.md": None}), "SKILL_WITHOUT_WORDS impact-analysis: "
        )

    def test_a_gap_that_is_filled_is_no_gap_any_more(self) -> None:
        path, held = "src/security_gates/coverage.rs", 'UNSAFE_CHECKED_LANGUAGES: &[&str] = &["rust"]'
        self.drawn_again(playbook, self.edited(path, held, held.replace('"rust"', '"rust", "go"')), "Rust, Go")
        every = ", ".join(f'"{word}"' for word in playbook.read_languages(REPO).named)
        self.refused(playbook, self.edited(path, held, held.replace('"rust"', every)), "STATUS_NOT_TRUE unsafe: ")
        self.refused(
            playbook,
            self.said(playbook, lambda d: next(c for c in d["cards"] if c["id"] == "unsafe").update(status="ready")),
            "STATUS_NOT_TRUE unsafe: ",
        )

    def test_a_verdict_that_the_server_no_longer_gives_is_refused(self) -> None:
        repo = self.edited("src/simplification/schema.rs", 'Self::Block => "block"', 'Self::Block => "stop"')
        self.refused(playbook, repo, 'EVIDENCE_MISSING_QUOTE feedback.holds[1].code:"block"')


if __name__ == "__main__":
    unittest.main()
