"""Start a program that judges, and let it load the scripts that judge, nothing else of this folder (ADR-0062, point 22).

    python3 -I scripts/ci_start.py scripts/PROGRAM.py [ARGUMENT...]

`python3 -I` leaves the folder of a program out of the import path. Put back, even at the end, the folder would answer
for each module that Python looks for and does not have: `subprocess` asks for `msvcrt` on every system, and a new file
of that name here would run in the job that merges. So the folder is never on the path. A name that starts as these
scripts do is read from the text of its file, not from a folder of that name nor from a compiled file. Any other name is
Python's own.
source: https://docs.python.org/3/library/importlib.html#importlib.abc.MetaPathFinder
"""

from importlib import import_module
from importlib.machinery import SourceFileLoader
from importlib.util import spec_from_file_location
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
NAMES = ("ci_", "proof_")


class Text(SourceFileLoader):
    """Reads the source each time. Python would take a compiled file beside it, which can say that nobody compares the
    two."""

    def get_code(self, fullname):
        path = self.get_filename(fullname)
        return self.source_to_code(self.get_data(path), path)


class Judges:
    """Finds the scripts of this folder by their name, once Python has not found one of its own."""

    @staticmethod
    def find_spec(name, path=None, target=None):
        file = HERE / f"{name}.py"
        if not name.startswith(NAMES) or not file.is_file():
            return None
        return spec_from_file_location(name, file, loader=Text(name, str(file)))


if __name__ == "__main__":
    sys.meta_path.append(Judges)
    program, *arguments = sys.argv[1:]
    github = import_module("ci_github")
    try:
        sys.exit(import_module(Path(program).stem).main(*arguments))
    except github.Unanswered:
        print(github.SILENCE, flush=True)
        raise
