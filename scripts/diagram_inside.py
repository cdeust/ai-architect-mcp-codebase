"""docs/diagrams/codebase-inside.svg: what the server is made of, from its modules and who uses whom.

docs/diagrams/codebase-inside.json gives each module its group and its words. The
modules, their files, the tools each one answers and every use are read from
`src/` (diagram_rust, diagram_server). A module that no group holds, and one that
is gone, are refused by name; a use that appears or goes makes the picture stale.
Each sentence of the picture, the words of a module that it shows too, names the
code and the test that hold it (diagram_evidence).
The same reading writes the tree of README.md and the table of docs/architecture.md.
"""

from __future__ import annotations

from typing import NamedTuple

from diagram_cards import PAPER, Card, View, card, closing, listed, named, panel, picture, prose, space, terms, FLUSH
from diagram_evidence import claim_reasons, sentence_reasons
from diagram_markdown import Block, claim_table, figure, folded, markdown_text
from diagram_rust import Crate, Unread, read_crate
from diagram_server import read_tools
from diagram_sources import Refused, Repo, Words, load_json, shape_reasons

DATA = "docs/diagrams/codebase-inside.json"
PICTURE = "docs/diagrams/codebase-inside.svg"
README = "README.md"
ARCHITECTURE = "docs/architecture.md"
KEYS = ("version", "about", "title", "lead", "closing", "groups", "facts", "folders", "holds")
GROUP_KEYS = ("id", "name", "title", "says", "colour", "shown", "modules", "holds")
# How many siblings the tree of README.md writes on one line, so that a line stays on a phone.
ON_A_LINE = 3


class Inside(NamedTuple):
    """What the picture is made of. `words` has the text of each module, and of each folder under its own name."""

    data: dict
    crate: Crate
    tools: dict[str, tuple[str, ...]]
    words: dict[str, str]
    number: dict[str, int]  # the card of each module


def _place(groups: list[dict], crate: Crate) -> tuple[dict[str, int], list[str]]:
    """The card of each module, and why the groups are not the modules of the crate, each once."""
    placed: dict[str, int] = {}
    reasons: list[str] = []
    for index, group in enumerate(groups):
        reasons += [f"MODULE_TWICE {name}" for name in group["modules"] if name in placed]
        reasons += [
            f"MODULE_NOT_IN_GROUP {group['id']}:{name}" for name in group["shown"] if name not in group["modules"]
        ]
        placed.update({name: index + 1 for name in group["modules"]})
    reasons += [f"MODULE_GONE {name}" for name in placed if name not in crate.modules]
    return placed, reasons + [
        f"MODULE_WITHOUT_GROUP {name}: give it a group and its words in {DATA}"
        for name in crate.modules
        if name not in placed
    ]


def _held_reasons(repo: Repo, data: dict) -> list[str]:
    """Why a sentence of the picture has no claim, or a claim no code or no test."""
    parts = [("lead", data, [data["lead"], data["closing"]])]
    for group in data["groups"]:
        shown = [group["modules"][name] for name in group["shown"] if name in group["modules"]]
        parts.append((group["id"], group, [group["says"], *shown]))
    return [
        reason
        for where, part, texts in parts
        for reason in [*claim_reasons(repo, part["holds"], f"{where}.holds"), *sentence_reasons(texts, part, where)]
    ]


def read_inside(repo: Repo) -> Inside:
    """The data with what the code says; raises Refused with every reason."""
    data = load_json(repo, DATA)
    shape = shape_reasons(data, KEYS, ("plain",), DATA)
    for index, group in enumerate([] if shape else data["groups"]):
        shape += shape_reasons(group, GROUP_KEYS, ("plain",), f"groups[{index}]")
    if shape:
        raise Refused(shape)
    try:
        crate = read_crate(repo)
    except Unread as unread:
        raise Refused([str(unread)]) from None
    number, reasons = _place(data["groups"], crate)
    reasons += _held_reasons(repo, data)
    if reasons:
        raise Refused(reasons)
    tools = read_tools(repo, crate)
    computed = {"modules": str(len(crate.modules)), "groups": str(len(data["groups"]))}
    words = Words(repo, data["facts"], computed)
    said = {key: words.fill(data[key], key) for key in ("title", "lead", "closing")}
    for group in data["groups"]:
        group["title"] = words.fill(group["title"], f"{group['id']}.title")
        group["says"] = words.fill(group["says"], f"{group['id']}.says")
        said |= {name: words.fill(text, f"modules.{name}") for name, text in group["modules"].items()}
    for part in (data, *data["groups"]):
        for claim in part["holds"]:
            claim["claim"] = words.fill(claim["claim"], "holds")
        part["plain"] = [words.fill(each, "plain") for each in part.get("plain", [])]
    data |= {key: said.pop(key) for key in ("title", "lead", "closing")}
    said |= {f"{name}/": words.fill(text, f"folders.{name}") for name, text in data["folders"].items()}
    if words.finish():
        raise Refused(words.finish())
    answers = {name: tuple(tool for tool in tools.full if tools.module[tool] == name) for name in crate.modules}
    return Inside(data, crate, answers, said, number)


def group_uses(inside: Inside, index: int) -> list[str]:
    """The other cards that the modules of a card use, each as its number and its name."""
    used = {
        inside.number[target] for name in inside.data["groups"][index]["modules"] for target in inside.crate.uses[name]
    }
    return [f"{number} {inside.data['groups'][number - 1]['name']}" for number in sorted(used - {index + 1})]


def _count(names: dict) -> str:
    return f"{len(names)} module{'' if len(names) == 1 else 's'}"


def _card(inside: Inside, index: int):
    group = inside.data["groups"][index]
    uses = group_uses(inside, index)
    where = group["id"]
    return card(
        Card(
            id=f"group-{where}",
            tag=group["name"],
            title=group["title"],
            ink=PAPER[group["colour"]],
            number=index + 1,
            aside=_count(group["modules"]),
            pieces=[
                prose(group["says"], where),
                space(12),
                panel([named([(name, inside.words[name]) for name in group["shown"]], where)]),
                space(12),
                terms([("Uses", listed(uses) if uses else "no other card")], where),
            ],
        )
    )


def description(inside: Inside) -> str:
    """The picture in words, for a reader who does not see it."""
    groups = [
        f"{index + 1} {group['name']}, {_count(group['modules'])}: {group['title'].lower()}; "
        f"it uses {', '.join(group_uses(inside, index)) or 'no other card'}"
        for index, group in enumerate(inside.data["groups"])
    ]
    return f"{inside.data['title']} {inside.data['lead']} {'. '.join(groups)}."


def _svg(inside: Inside) -> str:
    data = inside.data
    view = View(
        "AI-ARCHITECT-MCP-CODEBASE · INSIDE", data["title"], data["lead"], description(inside), f"{DATA} and src/"
    )
    cards = [_card(inside, index) for index in range(len(data["groups"]))]
    return picture(view, [*cards, closing("Every module", [prose(data["closing"], "closing", FLUSH), space(16)])])


# ---------------------------------------------------------------- the documents


def _paths(crate: Crate, name: str) -> str:
    """What the tree shows of a module: its folder when it has one of its own, or its file."""
    return f"{name}/" if any(path.startswith(f"src/{name}/") for path in crate.files[name]) else f"{name}.rs"


def _tree_rows(inside: Inside) -> list[tuple[str, str]]:
    """The lines of the tree under src/: the modules that the picture shows, each with its words, then the others."""
    rows = [("main.rs", "the program: it starts the server"), ("bin/", "the same program under its first name")]
    for group in inside.data["groups"]:
        rows += [(_paths(inside.crate, name), inside.words[name]) for name in group["shown"]]
        others = [_paths(inside.crate, name) for name in group["modules"] if name not in group["shown"]]
        rows += [(" · ".join(others[at : at + ON_A_LINE]), "") for at in range(0, len(others), ON_A_LINE)]
    return rows


def _tree(inside: Inside) -> list[str]:
    """The tree of the repository. A path that is gone is refused by scripts/check_doc_claims.py."""
    rows = _tree_rows(inside)
    width = max(len(left) for left, says in rows if says) + 1
    lines = [
        f"│   {'└' if index == len(rows) - 1 else '├'}── {f'{left:<{width}} ← {says}' if says else left}"
        for index, (left, says) in enumerate(rows)
    ]
    folders = [f"├── {name + '/':<{width + 4}} ← {inside.words[f'{name}/']}" for name in inside.data["folders"]]
    return [
        "```",
        "ai-architect-mcp-codebase/",
        "├── src/",
        *lines,
        *folders,
        "├── mcp-contract.json",
        "└── Cargo.toml",
        "```",
    ]


def _module_rows(inside: Inside, index: int) -> list[str]:
    group = inside.data["groups"][index]
    rows = [f"| **{index + 1} {markdown_text(group['name'])}** | {markdown_text(group['title'])} | | |"]
    for name in group["modules"]:
        tools, uses = (
            ", ".join(f"`{each}`" for each in names) for names in (inside.tools[name], inside.crate.uses[name])
        )
        rows.append(f"| `{name}` | {markdown_text(inside.words[name])} | {tools} | {uses} |")
    return rows


def _evidence(inside: Inside) -> list[str]:
    """What holds each sentence of the picture, as a part of the document that a reader opens."""
    parts = [inside.data, *inside.data["groups"]]
    claims = [claim for part in parts for claim in part["holds"]]
    plain = [each for part in parts for each in part["plain"]]
    return folded(
        "What holds this picture: the code and the test behind each sentence", claim_table(claims, plain, ARCHITECTURE)
    )


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the blocks of the documents that show it."""
    inside = read_inside(repo)
    says = description(inside)
    tree = Block(
        README,
        "codebase-inside",
        (DATA, "src/"),
        ["## Repository layout", "", *_tree(inside), "", figure(PICTURE, says, README)],
    )
    table = Block(
        ARCHITECTURE,
        "codebase-modules",
        (DATA, "src/"),
        [
            figure(PICTURE, says, ARCHITECTURE),
            "",
            "| Module | What it does | Tools it answers | Modules it uses |",
            "| --- | --- | --- | --- |",
            *(row for index in range(len(inside.data["groups"])) for row in _module_rows(inside, index)),
            "",
            *_evidence(inside),
        ],
    )
    return {PICTURE: _svg(inside)}, [tree, table]
