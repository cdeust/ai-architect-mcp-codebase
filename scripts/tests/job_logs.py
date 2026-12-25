"""A job as GitHub gives it, played from what its steps did: the steps, the annotations and the log.

The log is that of the steps, one after the other. A line that a step marks is an annotation too, whose number is that
of the line in the log of its step. A list of annotations begins with the last one that was written.
source: read in the jobs 155583601185 of cdeust/ai-architect-mcp-spec and 155416347138 of cdeust/architect-os
"""

from datetime import datetime, timedelta

BEGAN = datetime(2026, 12, 20, 0, 40)
LEVELS = {"error": "failure", "warning": "warning", "notice": "notice"}


def first_line(name):
    """How the log of a step of this name begins."""
    if name == "Set up job":
        return "Current runner version: '2.338.2'"
    if name.startswith("Pull "):
        return f"##[group]Pull down action image '{name.removeprefix('Pull ')}'"
    if name.startswith("Post "):
        return "Post job cleanup."
    return f"##[group]{name}" if name.startswith("Run ") else "##[group]Run actions/some-action@v1"


def note(message, level="error", title="", shows=""):
    """A line that is an annotation too. `shows` is what the log has before the message, as `fatal: ` of git."""
    return {"message": message, "level": level, "title": title, "shows": shows}


class Played:
    """`steps` are the name of each, how it ended, and what it did after its first line: a text or a note is a line, and
    a number the seconds that pass."""

    def __init__(self, *steps, begins=BEGAN):
        self.now, self.steps, self.annotations, self.lines = begins, [], [], []
        for name, conclusion, *did in steps:
            started, first = self.now, len(self.lines)
            for one in (first_line(name), *did):
                self.does(one, first)
            times = [f"{time:%Y-%m-%dT%H:%M:%SZ}" for time in (started, self.now)]
            step = {"name": name, "status": "completed", "conclusion": conclusion}
            self.steps.append({**step, "started_at": times[0], "completed_at": times[1]})
        self.annotations.reverse()

    def does(self, one, first):
        if isinstance(one, (int, float)):
            self.now += timedelta(seconds=one)
            return
        text = one
        if isinstance(one, dict):
            text = f"##[{one['level']}]{one['shows']}{one['message']}"
            said = {"title": one["title"], "message": one["message"], "annotation_level": LEVELS[one["level"]]}
            self.annotations.append({**said, "path": ".github", "start_line": len(self.lines) - first + 1})
        # A message of several lines is as many of the log.
        self.lines += [f"{self.now:%Y-%m-%dT%H:%M:%S}.{self.now.microsecond:06}7Z {line}" for line in text.split("\n")]

    @property
    def log(self):
        return "\ufeff" + "\r\n".join([*self.lines, ""])
