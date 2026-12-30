"""What the tests of the pictures share: the repository, a broken copy of it, and what a view answers to that copy."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import codebase_diagrams as cd  # noqa: E402  (imports follow the path fix)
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

    def reasons(self, view, repo: cd.Repo) -> list[str]:
        with self.assertRaises(Refused) as raised:
            view.draw(repo)
        return raised.exception.reasons

    def drawn_again(self, view, repo: cd.Repo, added: str) -> None:
        """The picture is drawn with `added`, so the one that is committed is stale."""
        svg = view.draw(repo)[0][view.PICTURE]
        self.assertNotEqual(svg, REPO.read(view.PICTURE))
        self.assertIn(added, svg)
        self.assertNotIn(added, REPO.read(view.PICTURE))

    def told_again(self, view, repo: cd.Repo, added: str) -> None:
        """The document is written with `added`, which the picture leaves out, so the one that is committed is stale."""
        [document] = {block.document for block in view.draw(repo)[1]}
        self.assertIn(added, self.page(view, repo))
        self.assertNotIn(added, REPO.read(document))

    def page(self, view, repo: cd.Repo) -> str:
        """Every line that a view writes in its document."""
        return "\n".join(line for block in view.draw(repo)[1] for line in block.lines)
