"""Tests for the pictures of this repository: each is refused, or drawn again, once the code says something else.

Every rule that ties a picture to the code is seen refusing a broken copy here: a
module, a use, a tool, a language, a skill, a number, a test or a sentence that
changed on one side alone. The workflows are in test_diagram_change.py.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import unittest
import xml.etree.ElementTree as ElementTree
from html import unescape
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import codebase_diagrams as cd  # noqa: E402  (imports follow the path fix)
import diagram_answer as answer  # noqa: E402
import diagram_banner as banner  # noqa: E402
import diagram_change as change  # noqa: E402
import diagram_inside as inside  # noqa: E402
import diagram_playbook as playbook  # noqa: E402
from diagram_fixtures import REPO, Views  # noqa: E402
from diagram_markdown import markdown_text  # noqa: E402
from diagram_sources import body_of  # noqa: E402
from diagram_story import description, read_story, told  # noqa: E402


class TheBannerFollowsTheServer(Views):
    ANSWER = "docs/diagrams/requests-get-impact.json"

    def answered(self, edit) -> cd.Repo:
        """The repository with another answer of the server."""
        answer = json.loads(REPO.read(self.ANSWER))
        edit(answer)
        return REPO.overlay({self.ANSWER: json.dumps(answer)})

    def test_the_picture_and_the_text_show_the_callers_that_the_server_named(self) -> None:
        answer = json.loads(REPO.read(self.ANSWER))
        names = [each["qualified_name"] for each in answer["callers"]]
        page, picture = REPO.read(banner.DOCUMENT), REPO.read(banner.PICTURE)
        # As a reader sees them: `<wbr>` is a place to cut a line, and no letter.
        shown = [unescape(each).replace("<wbr>", "") for each in re.findall(r"^- <code>(.*)</code>$", page, re.M)]
        self.assertEqual(shown, names)
        for name in [answer["qualified_name"], *names]:
            self.assertIn(name.rpartition("::")[2], picture)
        self.assertIn(f"*Who calls `{answer['qualified_name'].rpartition('::')[2]}` in ", page)

    def test_another_answer_asks_for_a_new_picture_and_a_new_text(self) -> None:
        def join(answer: dict) -> None:
            answer["callers"].append({"qualified_name": "src/new.py::<Late>::joined"})
            answer["callers_total"] += 1

        more = self.answered(join)
        self.drawn_again(banner, more, "5 functions call it:")
        self.drawn_again(banner, more, ">joined</text>")
        self.told_again(banner, more, "- <code>src/new.py::<wbr>&lt;Late&gt;::joined</code>")

    def test_an_answer_that_the_words_do_not_fit_is_refused(self) -> None:
        for change in ({"epistemic": "exact"}, {"callers_total": 5}, {"tool": "get_symbol"}, {"callers": []}):
            with self.subTest(change):
                self.refused(banner, self.answered(lambda answer: answer.update(change)), "EXAMPLE_NOT_READ ")
        self.refused(banner, self.said(banner, lambda d: d["example"].pop("release")), "DATA_BAD_SHAPE example")
        self.refused(banner, self.said(banner, lambda d: d["steps"][1].update(shows="x")), "LIST_UNKNOWN steps[1]")

    def test_a_language_that_joins_asks_for_a_new_line(self) -> None:
        [line] = [each for each in self.page(banner, REPO).splitlines() if each.startswith("**Reads ")]
        self.assertIn(", TypeScript (and JavaScript), ", line)
        names = line.removeprefix("**Reads ").removesuffix(".").split(" languages:** ")
        self.assertEqual(int(names[0]), len(names[1].replace(" and ", ", ").split(", ")))
        joined = self.edited("src/parser/language.rs", "pub enum Language {", "pub enum Language {\n    Zig,")
        self.told_again(banner, joined, f"**Reads {int(names[0]) + 1} languages:** ")
        self.assertIn("Zig", self.page(banner, joined))

    def test_a_count_written_by_hand_or_a_sentence_that_nothing_holds_is_refused(self) -> None:
        text = "It answers in 2 seconds."
        self.refused(banner, self.said(banner, lambda d: d.update(lead=text, plain=[text, "There can be others."])), "TEXT_WRITES_A_NUMBER lead")
        staged = self.said(banner, lambda d: d["steps"][0].update(says="It works in stages."))
        self.refused(banner, staged, "SENTENCE_WITHOUT_CLAIM banner: It works in stages.")

    def test_a_step_without_its_words_or_with_others_is_refused(self) -> None:
        self.refused(banner, self.said(banner, lambda d: d["steps"][0].pop("says")), "DATA_BAD_SHAPE steps[0]")
        self.refused(banner, self.said(banner, lambda d: d["steps"][1].update(more="x")), "DATA_BAD_SHAPE steps[1]")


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
        self.assertIn("── bridge.rs ", REPO.read(inside.DOCUMENT))

    def test_the_table_has_one_line_for_each_module_and_its_tools(self) -> None:
        read = inside.read_inside(REPO)
        lines = inside.draw(REPO)[1][1].lines
        for name in read.crate.modules:
            held = [line for line in lines if line.startswith(f"| `{name}` |")]
            self.assertEqual(len(held), 1, name)
            self.assertEqual([tool for tool in read.tools[name] if f"`{tool}`" not in held[0]], [])

    def test_the_words_of_a_module_that_the_picture_shows_need_their_claim(self) -> None:
        def reword(data: dict) -> None:
            data["groups"][0]["modules"]["server"] = "makes the coffee"

        self.refused(inside, self.said(inside, reword), "SENTENCE_WITHOUT_CLAIM door: makes the coffee")

    def test_the_number_of_tables_is_that_of_the_folder(self) -> None:
        repo = REPO.overlay({"src/decisions/new_rule.tsv": "a\tb\n"})
        self.assertNotEqual(self.page(inside, repo), self.page(inside, REPO))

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

    def test_every_way_out_is_refused_by_its_name(self) -> None:
        # The names of the standard library, those of the usual crates, and a program that opens the connection.
        for name, line in (
            ("UnixStream", "std::os::unix::net::UnixStream::connect(PATH)"),
            ("reqwest", "reqwest::blocking::get(ADDRESS)"),
        ):
            text = f"{REPO.read('src/server.rs')}\nfn call() {{ {line}; }}\n"
            self.refused(answer, REPO.overlay({"src/server.rs": text}), f"NAME_NOT_EXPECTED src/server.rs:{name}")

    def test_a_server_that_starts_another_program_is_refused(self) -> None:
        for value in ('"curl"', "program"):
            text = f"{REPO.read('src/server.rs')}\nfn call(program: &str) {{ Command::new({value}).spawn(); }}\n"
            self.refused(answer, REPO.overlay({"src/server.rs": text}), f"PROGRAM_NOT_EXPECTED src/server.rs:{value}")
        self.refused(answer, self.said(answer, lambda d: d["starts"].update(gone="x")), "PROGRAM_GONE gone")

    def test_a_name_in_a_comment_or_a_test_is_none(self) -> None:
        tested = 'use std::net::TcpStream; fn a() { Command::new("curl"); }'
        aside = f"\n// TcpStream\n#[cfg(test)]\nmod more_tests {{ {tested} }}\n"
        self.assertEqual(
            answer.draw(REPO.overlay({"src/bridge.rs": REPO.read("src/bridge.rs") + aside})), answer.draw(REPO)
        )

    def test_a_language_that_joins_is_told(self) -> None:
        self.told_again(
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

    def test_a_bound_that_changes_in_the_code_is_told(self) -> None:
        self.told_again(
            answer,
            self.edited(
                "src/parser/mod.rs", "PARSE_TIMEOUT_MICROS: u64 = 5_000_000", "PARSE_TIMEOUT_MICROS: u64 = 9_000_000"
            ),
            "9 seconds",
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

    def says(self, text: str) -> cd.Repo:
        """The first card with one sentence in place of its own, which a person has read."""

        def edit(card: dict) -> None:
            kept = [claim for claim in card["holds"] if claim["claim"] not in card["says"]]
            card.update(says=text, draws=[text], plain=[text], holds=kept)

        return self.card(edit)

    def test_a_number_written_in_a_text_is_refused(self) -> None:
        for text in ("It reads 11 languages.", "It reads eleven languages."):
            self.refused(answer, self.says(text), "TEXT_WRITES_A_NUMBER files.says")

    def test_a_card_without_what_holds_it_is_refused(self) -> None:
        self.refused(answer, self.card(lambda c: c.update(holds=[])), "DATA_NOT_LIST files.holds")
        self.refused(answer, self.card(lambda c: c.pop("holds")), "DATA_BAD_SHAPE cards[0]")
        self.refused(answer, self.card(lambda c: c["holds"][0].pop("test")), "DATA_BAD_SHAPE files.holds[0]")

    def test_a_sentence_without_its_claim_and_a_claim_that_is_not_said_are_refused(self) -> None:
        self.refused(
            answer,
            self.card(lambda c: c.update(says=c["says"] + " It flies.")),
            "SENTENCE_WITHOUT_CLAIM files: It flies.",
        )
        self.refused(answer, self.card(lambda c: c.update(says="It flies.")), "CLAIM_NOT_SAID files: The server walks")
        self.refused(
            answer, self.card(lambda c: c["holds"].append(c["holds"][0])), "CLAIM_TWICE files: The server walks"
        )
        self.refused(answer, self.card(lambda c: c.update(plain=["It flies."])), "CLAIM_NOT_SAID files: It flies.")
        self.refused(
            answer, self.said(answer, lambda d: d.update(lead="It flies.")), "SENTENCE_WITHOUT_CLAIM lead: It flies."
        )

    def test_a_picture_draws_only_sentences_of_its_own_card(self) -> None:
        self.refused(answer, self.card(lambda c: c.update(draws=["It flies."])), "DRAWN_NOT_SAID files: It flies.")
        self.refused(answer, self.card(lambda c: c.update(draws=[])), "DATA_NOT_LIST files.draws")
        self.refused(answer, self.card(lambda c: c.pop("draws")), "DATA_BAD_SHAPE cards[0]")
        foot = self.said(playbook, lambda d: d["closing"].update(draws=["It flies."]))
        self.refused(playbook, foot, "DRAWN_NOT_SAID closing: It flies.")

    def test_the_document_tells_every_sentence_that_the_picture_leaves_out(self) -> None:
        story = read_story(REPO, playbook.DATA, playbook.OWN, lambda data: playbook._lists(REPO, data))
        page = "\n".join(told(story))
        for index, card in enumerate(story.data["cards"]):
            head = f"{index + 1}. **{markdown_text(card['title'])}** (`{card['status']}`). "
            self.assertIn(head + markdown_text(card["says"]), page)
        parts = [*story.data["cards"], story.data["closing"]]
        for name, says in [row for part in parts for row in [*part["terms"], *part["rows"]]]:
            self.assertIn(f"- {markdown_text(name)}: {markdown_text(says)}", page)
        for view in (answer, playbook, change):
            self.assertIn("\n1. **", REPO.read(view.DOCUMENT))

    def test_the_description_tells_each_status_and_what_closes_the_picture(self) -> None:
        story = read_story(REPO, playbook.DATA, playbook.OWN, lambda data: playbook._lists(REPO, data))
        said = description(story)
        for index, card in enumerate(story.data["cards"]):
            self.assertIn(f"{index + 1}. {card['title']} ({card['status']}): {' '.join(card['draws'])}", said)
        foot = story.data["closing"]
        self.assertIn(f"{foot['title']}. {' '.join(foot['draws'])}", said)
        self.assertIn(", ".join(name for name, _ in foot["rows"]), said)
        for view in cd.VIEWS[2:]:
            words = ElementTree.fromstring(REPO.read(view.PICTURE)).findtext("{http://www.w3.org/2000/svg}desc")
            self.assertNotRegex(words, r"\.[.;]|[?!]\.|\.:", view.PICTURE)

    def test_a_test_that_cannot_fail_holds_nothing(self) -> None:
        path, name = "src/graph_freshness_tests.rs", "fn stale_when_a_manifested_file_changes_on_disk"
        self.refused(answer, self.edited(path, name, f"#[ignore]\n{name}"), "EVIDENCE_TEST_ASLEEP limits.holds[3].test")
        path = "scripts/tests/test_ci_review_dictates_merge.py"
        name = "    def test_no_review_of_this_head_holds_the_merge(self):\n"
        for old, new in (
            (name, f"{name}        pass\n"),
            (name, f"{name}        return\n"),
            (name, f"    @unittest.skip('later')\n{name}"),
        ):
            repo = self.edited(path, old, new)
            self.refused(change, repo, "EVIDENCE_TEST_ASLEEP merge.holds[2].test")

    def test_a_function_that_no_longer_does_what_is_said_is_refused(self) -> None:
        path = "src/ambiguity_policy.rs"
        held = body_of(REPO.read(path), "fn resolve")
        for rule in ("ImportMatch", "SameFileUnique", "PackageProximity"):
            without = held.replace(f"Evidence::{rule}", "Evidence::UniqueGlobal")
            reasons = self.reasons(answer, self.edited(path, held, without))
            self.assertTrue(any(f".code:Evidence::{rule}" in each for each in reasons), reasons)
        repo = self.edited("src/analyze_handlers/detect_changes_page.rs", '"risk_score": format!', '"score": format!')
        self.refused(playbook, repo, 'EVIDENCE_MISSING_QUOTE review.holds[1].code:"risk_score"')
        path = "scripts/ci_merge_policy.py"
        held = body_of(REPO.read(path), "def _open_threads")
        nothing = f"{held.splitlines()[0]}\n    return []\n\n\n"
        self.refused(change, self.edited(path, held, nothing), "EVIDENCE_MISSING_QUOTE merge.holds[3].code:isResolved")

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
        self.refused(answer, self.says("It reads {nothing}."), "TEXT_UNKNOWN_FACT files.says:nothing")
        unused = {"path": "src/parser/mod.rs", "after": "MAX_PARSE_BYTES: u64 = ", "unit": "MiB"}
        self.refused(answer, self.said(answer, lambda d: d["facts"].update(spare=unused)), "FACT_UNUSED facts.spare")
        self.refused(answer, self.card(lambda c: c.update(shows="nothing")), "LIST_UNKNOWN files:nothing")
        self.refused(
            answer, self.said(answer, lambda d: [c.pop("shows", None) for c in d["cards"]]), "LIST_NOT_SHOWN core_tools"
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
        self.refused(playbook, repo, 'EVIDENCE_MISSING_QUOTE feedback.holds[2].code:"block"')


if __name__ == "__main__":
    unittest.main()
