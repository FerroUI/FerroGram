#!/usr/bin/env python3
"""Finds components that leave before all of their hooks were called.

A component that runs again has to call the same hooks on every run. One that returns early on some
runs, above a hook, stops the application the first time it does so after a complete run. That is easy
to write and only shows in the state that takes the early way, so it is looked for here.

    python3 scripts/check-hooks.py
"""

import pathlib
import re
import sys

COMPONENT = re.compile(r"#\[component\(rerender[^\]]*\]\s*(?:(?:#\[[^\]]*\]|//[^\n]*)\s*)*(?:pub(?:\([a-z]+\))? )?fn (\w+)")
CLOSURE = re.compile(r"\|[^|\n]*\|\s*(?:->[^{]*)?\{")
STRING = re.compile(r'"(?:\\.|[^"\\])*"|//[^\n]*')
HOOK = re.compile(r"\buse_\w+(?:::<[^>]*>)?\(")


def block(text, start):
    """The end of the block whose brace is before `start`."""
    depth = 1
    while depth and start < len(text):
        depth += {"{": 1, "}": -1}.get(text[start], 0)
        start += 1
    return start


def blank(text, start, end):
    return text[:start] + re.sub(r"[^\n]", " ", text[start:end]) + text[end:]


def early(text):
    """The components of `text` with a return above a hook, each with the line of the return."""
    for match in STRING.finditer(text):
        text = blank(text, *match.span())
    for component in COMPONENT.finditer(text):
        start = text.index("{", component.end()) + 1
        body = text[start:block(text, start)]
        # What a closure returns from is the closure.
        at = 0
        while closure := CLOSURE.search(body, at):
            end = block(body, closure.end())
            # A hook that is called in the arguments of another call stays one.
            body = blank(body, closure.end(), end - 1)
            at = closure.end()
        hooks = [hook.start() for hook in HOOK.finditer(body)]
        for leave in re.finditer(r"\breturn\b", body):
            if hooks and leave.start() < hooks[-1]:
                yield component.group(1), text[: start + leave.start()].count("\n") + 1
                break


def main():
    root = pathlib.Path(__file__).resolve().parent.parent
    # These take the same way on every run: a row has at least one message, the page is of a chat or a
    # topic, and the keyboard is made once.
    constant = {"MessageRow", "BubbleBody", "PlacePage", "Board"}
    wrong = [
        f"{path.relative_to(root)}:{line}: {name} returns before its last hook"
        for path in sorted(root.glob("crates/*/src/**/*.rs"))
        for name, line in early(path.read_text(encoding="utf-8"))
        if name not in constant
    ]
    print("\n".join(wrong) or "every component calls all of its hooks on every run")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
