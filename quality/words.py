#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The names in the code, against the word list. Run by check.sh.

docs/glossary.md has a table of replaced words. None of them may be in the name
of a type, function, variable, field, enum case or file of Rust, Swift,
TypeScript, JavaScript, Python or shell code. A name is split at underscores,
hyphens and capital letters. Comments and strings are not read. Of shell code
only the names it declares are read.

words.txt names the places where a word is still right, one to a line:

    word  file-or-folder/  name-or-*  reason

--shrink removes the lines that nothing needs any more. It never adds one.
"""

from __future__ import annotations

import argparse
import io
import re
import sys
import tokenize
from collections.abc import Iterable, Iterator, Sequence
from pathlib import Path
from typing import Final, NamedTuple

import limits
import magic_numbers

PROG: Final = "words.py"
GLOSSARY: Final = limits.ROOT / "docs" / "glossary.md"
EXCEPTIONS: Final = limits.HERE / "words.txt"
SECTION: Final = "## Replaced words"
ENTRY_FIELDS: Final = 4
ANY_NAME: Final = "*"
# Other projects' code, and what describes their libraries
LEFT_OUT: Final = ("vendor/", "typings/")
ENDINGS: Final = {
    ".rs": "rust",
    ".swift": "swift",
    ".ts": "script",
    ".js": "script",
    ".py": "python",
    ".sh": "shell",
}

# The words of a name: snake_case, kebab-case, CamelCase and ACRONYMWord
PARTS: Final = re.compile(r"[A-Z]+(?![a-z])|[A-Z]?[a-z]+")
CODE_SPAN: Final = re.compile(r"`([^`]+)`")

SCRIPT: Final = re.compile(
    r"""(?P<skip> //[^\n]* | /\*.*?\*/
               | "(?:\\.|[^"\\\n])*" | '(?:\\.|[^'\\\n])*' | `(?:\\.|[^`\\])*` )
      | (?P<name> [A-Za-z_$][\w$]* )""",
    re.VERBOSE | re.DOTALL,
)

# What of shell code declares no name: here-documents, comments and quoted text
SHELL_TEXT: Final = re.compile(
    r"""(?<!<)<<-?[ \t]*\\?(['"]?)(?P<end>\w+)\1[^\n]*\n.*?^[ \t]*(?P=end)$
      | (?<![$\w{\\])\#[^\n]*
      | \\.
      | '[^']*'
      | "(?:\\.|[^"\\])*" """,
    re.VERBOSE | re.DOTALL | re.MULTILINE,
)
# Each finds, in its group "names", one name or a row of them
SHELL_NAMES: Final = tuple(
    re.compile(pattern, re.MULTILINE)
    for pattern in (
        r"(?:^|[;&|({)]|\b(?:then|do|else)\b)[ \t]*(?P<names>[A-Za-z_]\w*)\+?=",
        r"\b(?:local|readonly|export|declare|typeset)\b"
        r"(?P<names>(?:[ \t]+(?:-\w+|[A-Za-z_]\w*(?:=[^\s;]*)?))+)",
        r"\bfor[ \t]+(?P<names>[A-Za-z_]\w*)[ \t]+in\b",
        r"\bread\b(?P<names>(?:[ \t]+(?:-\w+|[A-Za-z_]\w*))+)",
        r"^[ \t]*(?:function[ \t]+)?(?P<names>[A-Za-z_][\w-]*)[ \t]*\(\)",
    )
)
SHELL_NAME: Final = re.compile(r"(?<![\w=-])[A-Za-z_][\w-]*")


class Rule(NamedTuple):
    """A replaced word, or words that follow each other, and what to write."""

    key: str  # as words.txt names it
    words: tuple[str, ...]
    instead: str


class Name(NamedTuple):
    """A name in the code, and its line."""

    line: int
    text: str


class Hit(NamedTuple):
    """A replaced word in a name."""

    file: str
    line: int
    name: str
    rule: Rule


class Entry(NamedTuple):
    """A line of words.txt: where a word is still right, and why."""

    key: str
    place: str  # a file, or a folder ending in "/"
    name: str
    reason: str

    def allows(self, hit: Hit) -> bool:
        """Whether this line covers the hit."""
        inside = self.place.endswith("/") and hit.file.startswith(self.place)
        return (
            self.key == hit.rule.key
            and (inside or hit.file == self.place)
            and self.name in (ANY_NAME, hit.name)
        )


def read_rules(glossary: str) -> tuple[Rule, ...]:
    """The rows of the table of replaced words."""
    _, found, rest = glossary.partition(f"\n{SECTION}\n")
    if not found:
        raise limits.LimitsError(f'{GLOSSARY.name} has no "{SECTION}"')
    rules: list[Rule] = []
    for line in rest.split("\n## ")[0].splitlines():
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        spans = CODE_SPAN.findall(cells[0])
        # The head of the table and the text around it have no word as code
        if not line.startswith("|") or not spans:
            continue
        if len(cells) == 1 or not cells[1]:
            raise limits.LimitsError(f"{GLOSSARY.name}: nothing to write instead of {spans[0]}")
        key = spans[0].replace(" ", "_")
        rules.extend(Rule(key, tuple(span.split()), cells[1]) for span in spans)
    if not rules:
        raise limits.LimitsError(f"{GLOSSARY.name}: the table of replaced words is empty")
    return tuple(rules)


def split(name: str) -> list[str]:
    """The words of a name, in small letters."""
    return [part.lower() for part in PARTS.findall(name)]


def has(parts: Sequence[str], words: tuple[str, ...]) -> bool:
    """Whether the words follow each other in `parts`; the last may be a plural."""
    size = len(words)
    for start in range(len(parts) - size + 1):
        *first, last = parts[start : start + size]
        if tuple(first) == words[:-1] and last in (words[-1], f"{words[-1]}s"):
            return True
    return False


def rules_in(name: str, rules: tuple[Rule, ...]) -> tuple[Rule, ...]:
    """The rules that a name breaks."""
    parts = split(name)
    return tuple(rule for rule in rules if has(parts, rule.words))


def code_names(source: str, swift: bool) -> Iterator[Name]:
    """The names of Rust or Swift code."""
    for token in magic_numbers.tokens_of(source, swift):
        if token.kind == "word":
            yield Name(token.line, token.text.replace("r#", "").strip("`"))


def script_names(source: str) -> Iterator[Name]:
    """The names of TypeScript or JavaScript."""
    line, seen = 1, 0
    for match in SCRIPT.finditer(source):
        if match["name"]:
            line += source.count("\n", seen, match.start())
            seen = match.start()
            yield Name(line, match["name"])


def python_names(source: str) -> Iterator[Name]:
    """The names of Python code."""
    for token in tokenize.generate_tokens(io.StringIO(source).readline):
        if token.type == tokenize.NAME:
            yield Name(token.start[0], token.string)


def shell_names(source: str) -> Iterator[Name]:
    """The names that shell code declares."""
    # The line ends stay, so that each name keeps its line
    code = SHELL_TEXT.sub(lambda match: "\n" * match[0].count("\n") or " ", source)
    for pattern in SHELL_NAMES:
        for match in pattern.finditer(code):
            line = code.count("\n", 0, match.start("names")) + 1
            # A value after = is no name
            for name in SHELL_NAME.findall(match["names"]):
                if not name.startswith("-"):
                    yield Name(line, name)


def names_of(language: str, source: str) -> Iterator[Name]:
    """The names of code in one of the languages."""
    if language in ("rust", "swift"):
        return code_names(source, language == "swift")
    if language == "script":
        return script_names(source)
    return python_names(source) if language == "python" else shell_names(source)


def language_of(file: str, source: str) -> str:
    """The language, by the file's ending or its first line; "" for no code."""
    ending = Path(file).suffix
    if ending:
        return ENDINGS.get(ending, "")
    first = source.split("\n", 1)[0]
    if not first.startswith("#!"):
        return ""
    if "python" in first:
        return "python"
    return "shell" if first.endswith("sh") else ""


def found_somewhere(rules: Sequence[Rule]) -> re.Pattern[str]:
    """Finds each place where a name could hold one of the words."""
    return re.compile("|".join("[_-]?".join(rule.words) for rule in rules), re.IGNORECASE)


def is_made(source: str) -> bool:
    """Whether a file says at its top that a program made it."""
    head = source.split("\n", 3)[:3]
    return any(line.startswith("//") and "do not edit" in line.lower() for line in head)


def check_file(file: str, source: str, rules: tuple[Rule, ...]) -> list[Hit]:
    """The replaced words in the names of one file, its own and its folders' too."""
    language = language_of(file, source)
    if not language or is_made(source):
        return []
    hits: list[Hit] = []
    path = Path(file)
    for part in (*path.parts[:-1], path.stem):
        hits.extend(Hit(file, 1, path.name, rule) for rule in rules_in(part, rules))
    # Reading names takes longer than looking for the words anywhere
    if found_somewhere(rules).search(source):
        try:
            names = list(names_of(language, source))
        except (magic_numbers.SourceError, tokenize.TokenError, SyntaxError) as error:
            raise limits.LimitsError(f"{file}: {error}") from error
        # Most names come again and again
        broken: dict[str, tuple[Rule, ...]] = {}
        for name in names:
            if name.text not in broken:
                broken[name.text] = rules_in(name.text, rules)
            hits.extend(Hit(file, name.line, name.text, rule) for rule in broken[name.text])
    return list(dict.fromkeys(hits))


def check(
    hits: Iterable[Hit], entries: Sequence[Entry]
) -> tuple[list[Hit], list[Entry], list[Entry]]:
    """The hits no line allows, the lines that are needed, and those that are not."""
    refused: list[Hit] = []
    needed: set[Entry] = set()
    for hit in hits:
        allowing = [entry for entry in entries if entry.allows(hit)]
        needed.update(allowing)
        if not allowing:
            refused.append(hit)
    used = [entry for entry in entries if entry in needed]
    return refused, used, [entry for entry in entries if entry not in needed]


def source_files() -> Iterator[tuple[str, str]]:
    """The files that may be code, with their text."""
    # All of them: one with no ending is code if its first line says so
    for name in sorted(limits.repo_files(["."])):
        ending = Path(name).suffix
        if ending and ending not in ENDINGS:
            continue
        if not name.startswith(LEFT_OUT):
            yield name, (limits.ROOT / name).read_text(encoding="utf-8", errors="replace")


def run(shrink: bool) -> int:
    """Prints what is wrong and returns the exit status."""
    rules = read_rules(GLOSSARY.read_text(encoding="utf-8"))
    entries = [Entry(*row) for row in limits.read_list(EXCEPTIONS, ENTRY_FIELDS)]
    hits = [hit for file, source in source_files() for hit in check_file(file, source, rules)]
    refused, used, unused = check(hits, entries)
    for hit in sorted(refused, key=lambda hit: (hit.file, hit.line, hit.name)):
        word = " ".join(hit.rule.words)
        print(f'{hit.file}:{hit.line}: "{word}" in {hit.name}: write "{hit.rule.instead}"')
    if refused:
        print(f"See docs/glossary.md. Where the word is right, quality/{EXCEPTIONS.name} says why.")
    if shrink:
        limits.write_list(EXCEPTIONS, [" ".join(entry) for entry in used])
    else:
        for entry in unused:
            print(f"no longer needed: {entry.key} {entry.place} {entry.name}")
        if unused:
            print("Smaller is good: run `./check.sh --shrink words` to record it.")
    return 1 if refused or (unused and not shrink) else 0


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description="The names in the code, against the word list. Run by check.sh.",
        epilog=f"example: python3 quality/{PROG} --shrink",
    )
    parser.add_argument(
        "--shrink", action="store_true", help="remove the lines of words.txt that nothing needs"
    )
    shrink: bool = parser.parse_args(argv).shrink
    try:
        return run(shrink)
    except (limits.LimitsError, OSError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
