#!/usr/bin/env python3
"""Show a reviewer every line a pull request changes, and name each file whose lines are not shown (ADR-0065).

Git shows no line of a file it takes for binary, and one NUL byte among the first 8,000 makes it take a script for one.
An author would so hide a change with one byte. Here, such a file is

  shown   with its lines, whatever its bytes are, unless they hold a terminal control character;
  named   when each of its versions is an image or a font, by its first bytes and by its name, in a plain file, or when
          it is removed;
  a cut   otherwise: nobody reads it, the input is not whole, and the publisher blocks.

An image that is named is not read: its bytes may hold anything after the first ones, and no check of its format would
prove otherwise, since a chunk of a PNG or a colour profile carries what one likes. What would run it is a line of
another file, which is shown, or the mode of this one: a program or a link is no image here.

`binary.txt` says it of each to every session, whichever part it answers for. An archive or a program is no image: a
session sees bytes, or it is a cut, for a person to look at. A NUL byte is written ␀ (U+2400) in the diff, wherever it
is: ripgrep, which the sessions search with, shows no line of a file that holds one. `head/` keeps the bytes as they
are.

A terminal control character that the pull request leaves in a file refuses it (ci_review_input.py). One that it takes
out is written by its number in the diff, <U+001B>: its author can do nothing more about it.

Only the standard library.

Sources: https://git-scm.com/docs/gitattributes#_marking_files_as_binary
https://github.com/git/git/blob/v2.43.0/xdiff-interface.c, buffer_is_binary: a NUL among the first 8,000 bytes
"""

from __future__ import annotations

import json
from typing import Any, NamedTuple

import ci_review_decisions as decisions
import ci_review_git as git_module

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
WITH_CONTROL = "in the diff, each terminal control character it takes out written by its number, as <U+001B>"
AS_TEXT = "in the diff, its bytes shown as text"
SAME_BYTES = "in the diff: its name or its mode changes, and not its bytes, which the default branch has"


class Unusual(NamedTuple):
    """A file with bytes that are no text: what is said of it, and what the diff shows of it (`decisions.display`)."""

    path: str
    said: str
    shows: str


class Compared(NamedTuple):
    """Two commits compared: the files that differ, the diff of each, and what is said of those that are no text."""

    changes: list[Any]
    sections: list[bytes]
    unusual: list[Unusual]

    def showing(self, *words: str) -> set[str]:
        """The files with bytes that are no text the diff shows this of."""
        return {one.path for one in self.unusual if one.shows in words}


def controls(text: str) -> bool:
    """True when a text holds a character that starts a terminal control."""
    return not CONTROL.isdisjoint(text)


def paths(changes: list[Any]) -> set[str]:
    return {name for change in changes for name in (change.path, change.was)}


def on_a_line(path: str) -> str:
    """A path on one line; one that could be read as two lines, or as none, is given as JSON writes it."""
    return path if path.isprintable() else json.dumps(path)


def without_removed(section: bytes) -> bytes:
    """The diff of a file with each terminal control that the pull request takes out written by its number: of the lines
    it removes, of the old name, and of the line of the version before with which git ends the head of a hunk. A line
    that it adds or keeps is left as it is."""
    text = git_module.text_of(section)
    if not controls(text):
        return section
    lines = [
        line if line[:1] in ("+", " ") else "".join(f"<U+{ord(one):04X}>" if one in CONTROL else one for one in line)
        for line in text.split("\n")
    ]
    return "\n".join(lines).encode("utf-8", errors="surrogateescape")


def clean(changes: list[Any], sections: list[bytes]) -> bool:
    """Whether no name and no line that these leave starts a terminal control. A name is looked at as it is: the diff
    has it as `without_removed` writes it, or as git escapes it."""
    left = [change.path for change in changes if change.status != "D"]
    return not any(map(controls, left)) and not any(controls(git_module.text_of(one)) for one in sections)


def known(path: str, mode: str, content: bytes) -> bool:
    """Whether this is an image or a font, by its first bytes and by its name, and neither a program nor a link."""
    if mode != git_module.PLAIN_MODE:
        return False
    name = path.lower()
    if name.endswith(".webp"):
        return content[:4] == b"RIFF" and content[8:12] == b"WEBP"
    return any(name.endswith(ends) and content.startswith(marks) for ends, marks in KNOWN.items())


def versions(change: Any) -> list[tuple[str, str, str]]:
    """The name, the mode and the blob of the file before and after; one only when it is added or removed."""
    sides = [(change.was, change.old_mode, change.old_blob), (change.path, change.mode, change.blob)]
    none = (git_module.ABSENT_MODE, git_module.SUBMODULE_MODE)
    return [side for side in sides if side[1] not in none]


def images(git: Any, changes: list[Any]) -> set[Any]:
    """Those of these files whose versions are all an image or a font."""
    contents = git.blobs(list(dict.fromkeys(blob for change in changes for _, _, blob in versions(change))))
    return {
        change for change in changes if all(known(path, mode, contents[blob]) for path, mode, blob in versions(change))
    }


def displayed(change: Any, image: bool, text: bytes) -> tuple[bytes | None, Unusual | None]:
    """What is shown of a file git takes for binary: its lines (`text`, empty for an image), or None for what git
    shows; and what is said of it."""
    facts = {"known_type": image, "readable": not controls(git_module.text_of(text)), "removed": change.status == "D"}
    says = decisions.display(**facts)
    if says == decisions.SHOWN:
        said = SAME_BYTES if change.old_blob == change.blob else AS_TEXT
        return text, None if NUL in text else Unusual(change.path, said, says)
    said = UNREAD if says == decisions.CUT else IMAGE if image else REMOVED
    return None, Unusual(change.path, said, says)


def compared(git: Any, base: str, head: str) -> Compared:
    changes = git.changes(base, head)
    found, unusual = [], []
    binaries = git.binaries(base, head)
    known_ones = images(git, [change for change, binary in zip(changes, binaries, strict=True) if binary])
    for change, section, binary in zip(changes, git.sections(base, head, changes), binaries, strict=True):
        text, said = None, None
        if binary:
            image = change in known_ones
            lines = b"" if image else git.text(base, head, change)
            # One that is removed whole is named: none of its lines is given.
            text, said = displayed(change, image, lines if change.status == "D" else without_removed(lines))
        section = section if text is None else lines
        shown = without_removed(section)
        remarks = [WITH_NUL] * (NUL in section) + [WITH_CONTROL] * (shown != section)
        if remarks and (said is None or said.shows == decisions.SHOWN):
            said = Unusual(change.path, "; ".join([*([said.said] if said else []), *remarks]), decisions.SHOWN)
        found.append(shown.replace(NUL, SEEN_NUL))
        unusual += [said] if said else []
    return Compared(changes, found, unusual)


def unread(found: Compared) -> str:
    """What is cut of the files, in the publisher's alphabet; empty when every file is shown or is of a known type."""
    count = len(found.showing(decisions.CUT))
    return f"{count} file{'s' if count > 1 else ''} of no known type not displayed" if count else ""


def listed(found: Compared) -> str:
    """The text of `binary.txt`: each file with bytes that are no text, and what the diff has of it."""
    return "".join(f"{on_a_line(one.path)}: {one.said}\n" for one in found.unusual)
