#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Limits that may only tighten. Run by check.sh.

  files    source files over 800 lines, against large-files.txt
  clippy   cargo's JSON messages on stdin, against long-functions.txt
  numbers  unnamed numbers in Rust and Swift, against numbers.txt

--shrink lowers or removes list entries. It never adds or raises one.
numbers --new writes numbers.txt where there is none.
"""

from __future__ import annotations

import argparse
import dataclasses
import json
import os
import re
import subprocess
import sys
from collections import defaultdict
from collections.abc import Callable, Iterable, Mapping, Sequence
from pathlib import Path
from typing import Final, TypeVar, cast

import magic_numbers

PROG: Final = "limits.py"
HERE: Final = Path(__file__).resolve().parent
ROOT: Final = HERE.parent

MAX_LINES: Final = 800
SOURCES: Final = ("*.rs", "*.swift", "*.c", "*.cpp", "*.h", "*.py", "*.sh")
# Data, not code
TABLES: Final = frozenset({"kindle/crates/lookup/engine/src/unicode_tables.rs"})

# Where numbers must be named
NUMBERED: Final = (
    "kindle/crates/*.rs",
    "macos/crates/*.rs",
    "macos/app/Sources/*.swift",
)
NUMBERS_HEADER: Final = (
    "# Unnamed numbers in each file, counted by limits.py numbers. It may only shrink."
)
NAME_IT: Final = "Name each new number as a constant, or use the shared size and spacing constants."

LINTS: Final = {
    "clippy::too_many_lines": "too_many_lines",
    "clippy::excessive_nesting": "excessive_nesting",
    "clippy::too_many_arguments": "too_many_arguments",
    "clippy::cognitive_complexity": "cognitive_complexity",
}

# rustfmt is checked too, so indentation shows which block holds what
FN: Final = re.compile(
    r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?"
    r'(?:(?:const|async|unsafe|extern(?:\s+"[^"]*")?)\s+)*fn\s+(\w+)'
)
OWNER: Final = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(impl\b.*|trait\s+\w+.*)")


class LimitsError(Exception):
    """Why the sizes could not be compared."""


@dataclasses.dataclass(frozen=True, order=True)
class Function:
    """A function that one lint of Clippy's finds too large."""

    crate: str
    lint: str
    name: str


# What a size belongs to: a file's name or a function.
Key = TypeVar("Key", str, Function)


@dataclasses.dataclass(frozen=True)
class Finding:
    """A size lint of Clippy's, at one place in the source."""

    lint: str
    crate: str
    file: str
    line: int
    column: int
    message: str


@dataclasses.dataclass
class Clippy:
    """What cargo's messages say."""

    findings: list[Finding] = dataclasses.field(default_factory=list[Finding])
    errors: list[str] = dataclasses.field(default_factory=list[str])
    built: bool = False


def read_list(path: Path, fields: int) -> list[list[str]]:
    """Rows of `fields` words; the last one may hold spaces."""
    if not path.exists():
        return []
    lines = path.read_text().splitlines()
    rows = [line.split(None, fields - 1) for line in lines if line and not line.startswith("#")]
    for row in rows:
        if len(row) != fields:
            raise LimitsError(f"{path.name}: a line has not {fields} words: {' '.join(row)}")
    return rows


def write_list(path: Path, rows: Iterable[str]) -> None:
    """Replaces the rows of a list and keeps its comments."""
    header = [line for line in path.read_text().splitlines() if line.startswith("#")]
    path.write_text("".join(f"{line}\n" for line in [*header, *rows]))


def compare(
    found: Mapping[Key, Sequence[int]],
    allowed: Mapping[Key, Sequence[int]],
    label: Callable[[Key, int], str],
) -> tuple[list[str], dict[Key, list[int]]]:
    """The problems, and the list after shrinking."""
    problems: list[str] = []
    kept: dict[Key, list[int]] = {}
    keys = list(found)
    keys.extend(key for key in allowed if key not in found)
    for key in sorted(keys):
        now = sorted(found.get(key, []), reverse=True)
        may = sorted(allowed.get(key, []), reverse=True)
        for i in range(max(len(now), len(may))):
            if i >= len(may):
                problems.append(f"new: {label(key, now[i])}")
            elif i >= len(now):
                problems.append(f"no longer needed: {label(key, may[i])}")
            elif now[i] > may[i]:
                problems.append(f"grew from {may[i]}: {label(key, now[i])}")
            elif now[i] < may[i]:
                problems.append(f"shrank from {may[i]}: {label(key, now[i])}")
        kept[key] = [min(a, b) for a, b in zip(now, may)]
    return problems, kept


def finish(problems: Sequence[str], name: str, shrink: bool) -> int:
    """Prints the problems and returns the exit status."""
    if not problems:
        return 0
    print("\n".join(problems))
    smaller = [p.startswith(("shrank", "no longer")) for p in problems]
    if any(smaller) and not shrink:
        print(f"Smaller is good: run `python3 quality/limits.py {name} --shrink` to record it.")
    return 0 if shrink and all(smaller) else 1


def repo_files(patterns: Iterable[str]) -> list[str]:
    """The files of these patterns that git has or would add."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *patterns],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split("\0")
    return [name for name in listed if name and (ROOT / name).is_file()]


def check_files(shrink: bool) -> int:
    """The source files over the limit."""
    found: dict[str, list[int]] = {}
    for name in repo_files(SOURCES):
        path = ROOT / name
        if name.startswith("vendor/") or name in TABLES:
            continue
        lines = path.read_bytes().count(b"\n")
        if lines > MAX_LINES:
            found[name] = [lines]
    store = HERE / "large-files.txt"
    allowed = {name: [int(size)] for size, name in read_list(store, 2)}
    problems, kept = compare(found, allowed, lambda name, size: f"{size} {name}")
    if shrink:
        rows = [(sizes[0], name) for name, sizes in kept.items() if sizes]
        rows.sort(key=lambda row: (-row[0], row[1]))
        write_list(store, [f"{size} {name}" for size, name in rows])
    return finish(problems, "files", shrink)


def is_counted(name: str, source: str) -> bool:
    """Whether a file's numbers must be named: not a test, build script or made file."""
    path = Path(name)
    if {"tests", "Tests", "examples"} & set(path.parts) or path.name.endswith("tests.rs"):
        return False
    # Made files say so at their top
    head = source.split("\n", 3)[:3]
    made = any(line.startswith("//") and "do not edit" in line.lower() for line in head)
    return path.name != "build.rs" and not made


def unnamed_numbers() -> dict[str, list[magic_numbers.Number]]:
    """The unnamed numbers of each file that has some."""
    found: dict[str, list[magic_numbers.Number]] = {}
    for name in repo_files(NUMBERED):
        source = (ROOT / name).read_text(encoding="utf-8")
        if not is_counted(name, source):
            continue
        swift = name.endswith(".swift")
        count = magic_numbers.swift_numbers if swift else magic_numbers.rust_numbers
        try:
            numbers = count(source)
        except magic_numbers.SourceError as error:
            raise LimitsError(f"{name}: {error}") from error
        if numbers:
            found[name] = numbers
    return found


def check_numbers(shrink: bool, new: bool) -> int:
    """The unnamed numbers, against the list; `new` writes a list where there is none."""
    store = HERE / "numbers.txt"
    if new and store.exists():
        raise LimitsError(f"{store.name} is there already: delete it to write it anew")
    found = unnamed_numbers()
    counts = {name: [len(numbers)] for name, numbers in found.items()}
    if new:
        store.write_text(f"{NUMBERS_HEADER}\n")
        write_list(store, [f"{counts[name][0]} {name}" for name in sorted(counts)])
        return 0
    allowed = {name: [int(size)] for size, name in read_list(store, 2)}
    problems, kept = compare(counts, allowed, lambda name, size: f"{size} {name}")
    if shrink:
        write_list(store, [f"{sizes[0]} {name}" for name, sizes in sorted(kept.items()) if sizes])
    over = [name for name in sorted(counts) if counts[name] > allowed.get(name, [0])]
    for name in over:
        for number in found[name]:
            print(f"{name}:{number.line}: {number.text}")
    if over:
        print(NAME_IT)
    return finish(problems, "numbers", shrink)


def function_name(lines: Sequence[str], first: int) -> str:
    """`Type::function` around the line at index `first`."""
    indent = len(lines[first]) - len(lines[first].lstrip())
    for i in range(first, -1, -1):
        match = FN.match(lines[i])
        if match and (i == first or len(match[1]) < indent):
            break
    else:
        # too_many_lines may start at the attributes above the function
        match = next((m for m in map(FN.match, lines[first:]) if m), None)
        return match[2] if match else "(outside functions)"
    name, depth = match[2], len(match[1])
    for line in reversed(lines[:i]):
        owner = OWNER.match(line)
        if owner and len(owner[1]) < depth:
            head = re.sub(r"^(impl|trait)(<.*?>)?\s+", "", owner[2].split("{")[0].strip())
            head = head.split(" for ")[-1].split(" where ")[0]
            return f"{re.split(r'[<:( ]', head)[0]}::{name}"
    return name


def fields(value: object) -> dict[str, object]:
    """An object of cargo's JSON."""
    if not isinstance(value, dict):
        raise LimitsError("a message of cargo's is not as expected: no object")
    # isinstance says nothing about the keys; those of JSON are strings.
    return cast("dict[str, object]", value)


def items(value: object) -> list[object]:
    """A list of cargo's JSON."""
    if not isinstance(value, list):
        raise LimitsError("a message of cargo's is not as expected: no list")
    # isinstance says nothing about the items, which may be anything.
    return cast("list[object]", value)


def text(value: object) -> str:
    """A string of cargo's JSON."""
    if not isinstance(value, str):
        raise LimitsError("a message of cargo's is not as expected: no string")
    return value


def number(value: object) -> int:
    """A whole number of cargo's JSON."""
    if not isinstance(value, int):
        raise LimitsError("a message of cargo's is not as expected: no number")
    return value


def read_clippy(lines: Iterable[str]) -> Clippy:
    """Reads cargo's JSON messages, one to a line. Other lines are passed over."""
    result = Clippy()
    seen: set[tuple[str, str, int, int]] = set()
    for line in lines:
        if not line.startswith("{"):
            continue
        parsed: object = json.loads(line)
        message = fields(parsed)
        reason = message.get("reason")
        if reason == "build-finished":
            result.built = message.get("success") is True
        if reason != "compiler-message":
            continue
        diagnostic = fields(message.get("message"))
        code = diagnostic.get("code")
        lint = LINTS.get(text(fields(code).get("code"))) if code else None
        if lint is None:
            if diagnostic.get("level") != "failure-note" and diagnostic.get("spans"):
                result.errors.append(text(diagnostic.get("rendered")))
            continue
        spans = [fields(span) for span in items(diagnostic.get("spans"))]
        primary = [span for span in spans if span.get("is_primary")]
        if not primary:
            raise LimitsError(f"a message of cargo's names no place: {lint}")
        span = primary[0]
        file = text(span.get("file_name"))
        start, column = number(span.get("line_start")), number(span.get("column_start"))
        # The same code is linted once for the library and once for its tests
        if (lint, file, start, column) in seen:
            continue
        seen.add((lint, file, start, column))
        manifest = Path(text(message.get("manifest_path")))
        crate = manifest.parent.relative_to(ROOT / "kindle" / "crates").as_posix()
        said = text(diagnostic.get("message"))
        result.findings.append(Finding(lint, crate, file, start, column, said))
    return result


def sizes_of(findings: Iterable[Finding]) -> dict[Function, list[int]]:
    """The sizes of each function that the findings name."""
    sources: dict[str, list[str]] = {}
    counts: defaultdict[Function, int] = defaultdict(int)
    found: defaultdict[Function, list[int]] = defaultdict(list)
    for finding in findings:
        if finding.file not in sources:
            sources[finding.file] = (ROOT / "kindle" / finding.file).read_text().splitlines()
        name = function_name(sources[finding.file], finding.line - 1)
        key = Function(finding.crate, finding.lint, name)
        size = re.search(r"\((\d+)/\d+\)", finding.message)
        if size:
            found[key].append(int(size[1]))
        else:
            # Clippy names no depth, so count the blocks that are too deep
            counts[key] += 1
    for key, count in counts.items():
        found[key].append(count)
    return dict(found)


def check_clippy(shrink: bool) -> int:
    """The functions over Clippy's limits, from cargo's messages on stdin."""
    clippy = read_clippy(sys.stdin)
    found = sizes_of(clippy.findings)
    if clippy.errors:
        print("".join(dict.fromkeys(clippy.errors)), end="")
    if not clippy.built:
        sys.stdout.flush()
        print(f"{PROG}: the build failed, so the sizes were not compared.", file=sys.stderr)
        return 1

    store = HERE / "long-functions.txt"
    allowed: defaultdict[Function, list[int]] = defaultdict(list)
    for crate, lint, size, name in read_list(store, 4):
        allowed[Function(crate, lint, name)].append(int(size))
    problems, kept = compare(
        found, allowed, lambda key, size: f"{key.crate} {key.lint} {size} {key.name}"
    )
    if shrink:
        write_list(
            store,
            [
                f"{key.crate} {key.lint} {size} {key.name}"
                for key, sizes in sorted(kept.items())
                for size in sizes
            ],
        )
    status = finish(problems, "clippy", shrink)
    return 1 if clippy.errors else status


def command_line() -> argparse.ArgumentParser:
    """The parser. --shrink is taken before and after the command."""
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument(
        "--shrink",
        action="store_true",
        default=argparse.SUPPRESS,
        help="lower or remove list entries, never add or raise one",
    )
    parser = argparse.ArgumentParser(
        prog=PROG,
        parents=[common],
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description="Limits that may only tighten. Run by check.sh.",
        epilog=f"example: python3 quality/{PROG} files --shrink",
    )
    commands = parser.add_subparsers(dest="command", metavar="COMMAND", required=True)
    for name, what, example in (
        ("files", "source files over 800 lines, against large-files.txt", "files"),
        ("clippy", "cargo's JSON messages on stdin, against long-functions.txt", "clippy"),
        ("numbers", "unnamed numbers in Rust and Swift, against numbers.txt", "numbers"),
    ):
        command = commands.add_parser(
            name,
            help=what,
            description=f"{what[0].upper()}{what[1:]}."
            + (" On a terminal it runs check.sh clippy." if name == "clippy" else ""),
            epilog=f"example: python3 quality/{PROG} {example}",
            parents=[common],
        )
        if name == "numbers":
            command.add_argument(
                "--new", action="store_true", help="write numbers.txt, only where there is none"
            )
    return parser


def run(command: str, shrink: bool, new: bool) -> int:
    """Does one command and returns the exit status."""
    if command == "files":
        return check_files(shrink)
    if command == "numbers":
        return check_numbers(shrink, new)
    if not sys.stdin.isatty():
        return check_clippy(shrink)
    # Shrinking needs a fresh clippy run, which check.sh knows how to do
    check = [str(ROOT / "check.sh"), "clippy", *(["--shrink"] if shrink else [])]
    return subprocess.run(check, check=False).returncode


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    try:
        args = command_line().parse_args(argv)
        command: str = args.command
        new: bool = getattr(args, "new", False)
        status = run(command, shrink="shrink" in args, new=new)
        sys.stdout.flush()
    except KeyboardInterrupt:
        return 130
    except BrokenPipeError:
        # So that the interpreter's own flush at the end says nothing either.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
        return 1
    except (LimitsError, OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return status


if __name__ == "__main__":
    sys.exit(main())
