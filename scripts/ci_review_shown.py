#!/usr/bin/env python3
"""Show a reviewer every line a pull request changes, and name each file whose lines are not shown (ADR-0064).

Git shows no line of a file it takes for binary, and one NUL byte among the first 8,000 makes it take a script for one.
An author would so hide a change with one byte. Here, such a file is

  shown   with its lines, whatever its bytes are, unless they hold a terminal control character;
  named   when each of its versions is an image or a font, by its first bytes and by its name, or when it is removed;
  a cut   otherwise: nobody reads it, the input is not whole, and the publisher blocks.

`binary.txt` says it of each to every session, whichever part it answers for. An archive or a program is no image: a
session sees bytes, or it is a cut, for a person to look at. A NUL byte is written ␀ (U+2400) in the diff, wherever it
is: ripgrep, which the sessions search with, shows no line of a file that holds one. `head/` keeps the bytes as they
are.

Only the standard library.

Sources: https://git-scm.com/docs/gitattributes#_marking_files_as_binary
https://github.com/git/git/blob/v2.43.0/xdiff-interface.c, buffer_is_binary: a NUL among the first 8,000 bytes
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path
from typing import Any, NamedTuple


def _beside(name: str) -> Any:
    """A file beside this one, loaded by its path; the one that is loaded already, when it is, so that both speak of
    the same exceptions."""
    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
        sys.modules[name] = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(sys.modules[name])
    return sys.modules[name]


decisions = _beside("ci_review_decisions")
git_module = _beside("ci_review_git")

# The characters that start a terminal control: ESC, and the C1 controls U+0080 to U+009F, the one-character forms
# of ESC Fe (CSI U+009B, OSC U+009D, DCS U+0090, ...), which a terminal may act on too.
# source: ECMA-48 (5th edition, 1991), 5.3 "Control functions" and 8.3, the C1 set; Unicode, General Category Cc.
# They are looked for as characters of the text, never as bytes: the byte 0x9B occurs inside ordinary UTF-8
# characters (ě, ś, ⚛, much CJK), which are no control.
CONTROL = frozenset(["\x1b", *(chr(code) for code in range(0x80, 0xA0))])
# The first bytes of an image or of a font, by the ends of the names it has.
# source: https://mimesniff.spec.whatwg.org/#matching-an-image-type-pattern and #matching-a-font-type-pattern. BMP is
# left out: two letters of the alphabet are its whole mark.
KNOWN = {
    (".png",): (b"\x89PNG\r\n\x1a\n",),
    (".jpg", ".jpeg"): (b"\xff\xd8\xff",),
    (".gif",): (b"GIF87a", b"GIF89a"),
    (".ico",): (b"\x00\x00\x01\x00",),
    (".ttf",): (b"\x00\x01\x00\x00",),
    (".otf",): (b"OTTO",),
    (".woff",): (b"wOFF",),
    (".woff2",): (b"wOF2",),
}
NUL, SEEN_NUL = b"\0", "␀".encode()

IMAGE = "not in the diff: an image or a font"
REMOVED = "not in the diff: the pull request removes it, and the default branch has it"
UNREAD = "not in the diff, and read by nobody: of no known type, with terminal control characters among its bytes"
WITH_NUL = "in the diff, each NUL byte written ␀"
AS_TEXT = "in the diff, its bytes shown as text"


class Unusual(NamedTuple):
    """A file with bytes that are no text: what is said of it, and whether it is a cut."""

    path: str
    said: str
    cut: bool


class Compared(NamedTuple):
    """Two commits compared: the files that differ, the diff of each, and what is said of those that are no text."""

    changes: list[Any]
    sections: list[bytes]
    unusual: list[Unusual]


def controls(text: str) -> bool:
    """True when a text holds a character that starts a terminal control."""
    return not CONTROL.isdisjoint(text)


def paths(changes: list[Any]) -> set[str]:
    return {name for change in changes for name in (change.path, change.was)}


def on_a_line(path: str) -> str:
    """A path on one line; one that could be read as two lines, or as none, is given as JSON writes it."""
    return path if path.isprintable() else json.dumps(path)


def clean(changes: list[Any], sections: list[bytes]) -> bool:
    """Whether no name and no line of these starts a terminal control. A name is looked at as it is: the diff shows a
    control byte of a name as an escape of printable characters."""
    return not any(map(controls, paths(changes))) and not any(controls(git_module.text_of(one)) for one in sections)


def known(path: str, content: bytes) -> bool:
    """Whether this is an image or a font, by its first bytes and by its name."""
    name = path.lower()
    if name.endswith(".webp"):
        return content[:4] == b"RIFF" and content[8:12] == b"WEBP"
    return any(name.endswith(ends) and content.startswith(marks) for ends, marks in KNOWN.items())


def versions(change: Any) -> list[tuple[str, str]]:
    """The name and the blob of the file before and after; one only when it is added or removed."""
    sides = [(change.was, change.old_mode, change.old_blob), (change.path, change.mode, change.blob)]
    none = (git_module.ABSENT_MODE, git_module.SUBMODULE_MODE)
    return [(path, blob) for path, mode, blob in sides if mode not in none]


def images(git: Any, changes: list[Any]) -> set[Any]:
    """Those of these files whose versions are all an image or a font."""
    contents = git.blobs(list(dict.fromkeys(blob for change in changes for _, blob in versions(change))))
    return {change for change in changes if all(known(path, contents[blob]) for path, blob in versions(change))}


def displayed(git: Any, base: str, head: str, change: Any, image: bool) -> tuple[bytes | None, Unusual | None]:
    """What is shown of a file git takes for binary: its lines, or None for what git shows; and what is said of it."""
    text = b"" if image else git.text(base, head, change)
    facts = {"known_type": image, "readable": not controls(git_module.text_of(text)), "removed": change.status == "D"}
    says = decisions.display(**facts)
    if says == decisions.SHOWN:
        return text, None if NUL in text else Unusual(change.path, AS_TEXT, False)
    said = UNREAD if says == decisions.CUT else IMAGE if image else REMOVED
    return None, Unusual(change.path, said, says == decisions.CUT)


def compared(git: Any, base: str, head: str) -> Compared:
    changes = git.changes(base, head)
    found, unusual = [], []
    binaries = git.binaries(base, head)
    known_ones = images(git, [change for change, binary in zip(changes, binaries, strict=True) if binary])
    for change, section, binary in zip(changes, git.sections(base, head, changes), binaries, strict=True):
        text, said = displayed(git, base, head, change, change in known_ones) if binary else (None, None)
        section = section if text is None else text
        if said is None and NUL in section:
            said = Unusual(change.path, WITH_NUL, False)
        found.append(section.replace(NUL, SEEN_NUL))
        unusual += [said] if said else []
    return Compared(changes, found, unusual)


def unread(found: Compared) -> str:
    """What is cut of the files, in the publisher's alphabet; empty when every file is shown or is of a known type."""
    count = sum(one.cut for one in found.unusual)
    return f"{count} file{'s' if count > 1 else ''} of no known type not displayed" if count else ""


def listed(found: Compared) -> str:
    """The text of `binary.txt`: each file with bytes that are no text, and what the diff has of it."""
    return "".join(f"{on_a_line(one.path)}: {one.said}\n" for one in found.unusual)
