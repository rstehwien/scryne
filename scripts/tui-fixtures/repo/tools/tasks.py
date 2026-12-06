"""Count the tasks in a Markdown file: a small Python file for Source's highlighting."""

import re
import sys
from pathlib import Path

TASK = re.compile(r"^\s*[-*] \[( |x)\] (.+)$")


def tasks(text: str) -> list[tuple[bool, str]]:
    """Each checkbox's state and text, in order."""
    found = []
    for line in text.splitlines():
        match = TASK.match(line)
        if match:
            found.append((match.group(1) == "x", match.group(2)))
    return found


def main(argv: list[str]) -> int:
    path = Path(argv[1] if len(argv) > 1 else "README.md")
    found = tasks(path.read_text(encoding="utf-8"))
    done = sum(1 for checked, _ in found if checked)
    print(f"{path}: {done} of {len(found)} tasks done")
    for checked, name in found:
        print(f"  [{'x' if checked else ' '}] {name}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
