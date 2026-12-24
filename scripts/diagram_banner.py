"""assets/banner.svg: the first picture of README.md, which says what this server is.

The words are in docs/diagrams/codebase-banner.json. How many tools there are,
and which languages, is read from the code: a banner that says otherwise is stale.
Each of its sentences names the code and the test that hold it (diagram_evidence).
"""

from __future__ import annotations

from html import escape

from diagram_cards import FLUSH, View, picture, space, stack, terms
from diagram_evidence import claim_reasons, sentence_reasons
from diagram_markdown import Block
from diagram_rust import Unread, read_crate
from diagram_server import read_languages, read_tools
from diagram_sources import Refused, Repo, Words, load_json, shape_reasons
from diagram_story import sentence

DATA = "docs/diagrams/codebase-banner.json"
PICTURE = "assets/banner.svg"
README = "README.md"
KEYS = ("version", "about", "kicker", "title", "lead", "rows", "holds")


def _numbers(repo: Repo) -> dict[str, str]:
    """What the banner counts, from the code."""
    try:
        crate = read_crate(repo)
    except Unread as unread:
        raise Refused([str(unread)]) from None
    languages = read_languages(repo)
    names = languages.deep + languages.shallow
    return {
        "tools": str(len(read_tools(repo, crate).full)),
        "languages": str(len(names)),
        "language_names": ", ".join(names),
    }


def read_banner(repo: Repo) -> dict:
    """The data with its values; raises Refused with every reason."""
    data = load_json(repo, DATA)
    shape = shape_reasons(data, KEYS, ("plain",), DATA)
    if shape:
        raise Refused(shape)
    texts = [data["lead"], *(says for _, says in data["rows"])]
    reasons = [*claim_reasons(repo, data["holds"], "banner.holds"), *sentence_reasons(texts, data, "banner")]
    if reasons:
        raise Refused(reasons)
    words = Words(repo, {}, _numbers(repo))
    said = {key: words.fill(data[key], key) for key in ("kicker", "title", "lead")}
    said["rows"] = [(words.fill(name, "rows"), words.fill(says, "rows")) for name, says in data["rows"]]
    if words.finish():
        raise Refused(words.finish())
    return said


def description(said: dict) -> str:
    """The banner in words, for a reader who does not see it."""
    rows = [sentence(f"{name}: {says}") for name, says in said["rows"]]
    return " ".join([f"ai-architect-mcp-codebase. {sentence(said['title'])}", said["lead"], *rows])


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the block of the document that shows it."""
    said = read_banner(repo)
    says = description(said)
    view = View(said["kicker"], said["title"], said["lead"], says, f"{DATA} and src/")
    image = f'  <img src="{PICTURE}" alt="{escape(says)}" width="100%"/>'
    return {PICTURE: picture(view, [stack([terms(said["rows"], "banner", FLUSH), space(10)])])}, [
        Block(README, "codebase-banner", (DATA, "src/"), [image])
    ]
