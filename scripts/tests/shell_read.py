"""What the tests that read the text of a step or of a script share: the marks of the shell, apart from the same
characters in what is quoted."""

# What a mark becomes where the shell reads none.
NO_MARK = str.maketrans("|&;()<>!\n", "_" * 9)


def marks_of(text):
    """The text without its comments, and without the marks that stand between quotes, each where it was. A command in
    `$(...)` is one inside quotes too, so its marks stay.
    source: https://pubs.opengroup.org/onlinepubs/9799919799/utilities/V3_chap02.html, 2.2 Quoting, 2.3 Token
    Recognition and 2.6.3 Command Substitution"""
    out, at = [], 0
    # What is open: `"`, or for a command the number of its parentheses that are open.
    inside = [0]
    while at < len(text):
        one, quoted = text[at], inside[-1] == '"'
        end = at + 1
        if one == "\\":
            # A line that goes on is one line.
            end = at + 2
            out.append(" " if text[at:end] == "\\\n" else text[at:end].translate(NO_MARK))
        elif text.startswith("$(", at):
            end = at + 2
            inside.append(1)
            out.append("$(")
        elif one == '"':
            inside.pop() if quoted else inside.append('"')
            out.append(one)
        elif quoted:
            out.append(one.translate(NO_MARK))
        elif one == "'":
            end = text.find("'", at + 1) + 1 or len(text)
            out.append(text[at:end].translate(NO_MARK))
        elif one == "#" and (at == 0 or text[at - 1] in " \t\n;&|("):
            end = at + len(text[at:].partition("\n")[0])
        else:
            if len(inside) > 1 and one in "()":
                inside[-1] += 1 if one == "(" else -1
                if not inside[-1]:
                    inside.pop()
            out.append(one)
        at = end
    return "".join(out)
