#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Size limits that may only tighten. Run by check.sh.

  files    source files over 800 lines, against large-files.txt
  clippy   cargo's JSON messages on stdin, against long-functions.txt

--shrink lowers or removes list entries. It never adds or raises one.
"""

import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent

MAX_LINES = 800
SOURCES = ("*.rs", "*.swift", "*.c", "*.cpp", "*.h", "*.py", "*.sh")
# Data, not code
TABLES = {"kindle/crates/lookup/engine/src/unicode_tables.rs"}

LINTS = {
    "clippy::too_many_lines": "too_many_lines",
    "clippy::excessive_nesting": "excessive_nesting",
    "clippy::too_many_arguments": "too_many_arguments",
    "clippy::cognitive_complexity": "cognitive_complexity",
}

# rustfmt is checked too, so indentation shows which block holds what
FN = re.compile(r'^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern(?:\s+"[^"]*")?)\s+)*fn\s+(\w+)')
OWNER = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(impl\b.*|trait\s+\w+.*)")


def read_list(path, fields):
    """Rows of `fields` words; the last one may hold spaces"""
    if not path.exists():
        return []
    lines = path.read_text().splitlines()
    return [line.split(None, fields - 1) for line in lines if line and not line.startswith("#")]


def write_list(path, rows):
    header = [line for line in path.read_text().splitlines() if line.startswith("#")]
    path.write_text("".join(f"{line}\n" for line in header + rows))


def compare(found, allowed, label):
    """Both are {key: [sizes]}. Returns (problems, the list after shrinking)"""
    problems, kept = [], {}
    for key in sorted(set(found) | set(allowed)):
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


def finish(problems, name, shrink):
    if not problems:
        return 0
    print("\n".join(problems))
    if any(p.startswith(("shrank", "no longer")) for p in problems) and not shrink:
        print(f"Smaller is good: run `python3 quality/limits.py {name} --shrink` to record it.")
    return 0 if shrink and all(p.startswith(("shrank", "no longer")) for p in problems) else 1


def check_files(shrink):
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *SOURCES],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout.split("\0")
    found = {}
    for name in listed:
        path = ROOT / name
        if not name or name.startswith("vendor/") or name in TABLES or not path.is_file():
            continue
        lines = path.read_bytes().count(b"\n")
        if lines > MAX_LINES:
            found[name] = [lines]
    store = HERE / "large-files.txt"
    allowed = {name: [int(size)] for size, name in read_list(store, 2)}
    problems, kept = compare(found, allowed, lambda name, size: f"{size} {name}")
    if shrink:
        rows = [(sizes[0], name) for name, sizes in kept.items() if sizes]
        write_list(store, [f"{size} {name}" for size, name in sorted(rows, key=lambda r: (-r[0], r[1]))])
    return finish(problems, "files", shrink)


def function_name(lines, first):
    """`Type::function` around the line at index `first`"""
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


def check_clippy(shrink):
    seen, errors, sources = set(), [], {}
    counts = defaultdict(int)
    found = defaultdict(list)
    built = False
    for line in sys.stdin:
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message["reason"] == "build-finished":
            built = message["success"]
        if message["reason"] != "compiler-message":
            continue
        diagnostic = message["message"]
        lint = LINTS.get((diagnostic.get("code") or {}).get("code"))
        if lint is None:
            if diagnostic["level"] != "failure-note" and diagnostic["spans"]:
                errors.append(diagnostic["rendered"])
            continue
        span = next(s for s in diagnostic["spans"] if s["is_primary"])
        # The same code is linted once for the library and once for its tests
        where = (lint, span["file_name"], span["line_start"], span["column_start"])
        if where in seen:
            continue
        seen.add(where)
        crate = Path(message["manifest_path"]).parent.relative_to(ROOT / "kindle" / "crates").as_posix()
        file = span["file_name"]
        if file not in sources:
            sources[file] = (ROOT / "kindle" / file).read_text().splitlines()
        key = (crate, lint, function_name(sources[file], span["line_start"] - 1))
        size = re.search(r"\((\d+)/\d+\)", diagnostic["message"])
        if size:
            found[key].append(int(size[1]))
        else:
            # Clippy names no depth, so count the blocks that are too deep
            counts[key] += 1
    for key, count in counts.items():
        found[key].append(count)

    if errors:
        print("".join(dict.fromkeys(errors)), end="")
    if not built:
        print("The build failed, so the sizes were not compared.")
        return 1

    store = HERE / "long-functions.txt"
    allowed = defaultdict(list)
    for crate, lint, size, name in read_list(store, 4):
        allowed[(crate, lint, name)].append(int(size))
    problems, kept = compare(found, allowed, lambda key, size: f"{key[0]} {key[1]} {size} {key[2]}")
    if shrink:
        write_list(store, [f"{c} {l} {size} {n}" for (c, l, n), sizes in sorted(kept.items()) for size in sizes])
    status = finish(problems, "clippy", shrink)
    return 1 if errors else status


def main():
    args = sys.argv[1:]
    shrink = "--shrink" in args
    args = [a for a in args if a != "--shrink"]
    if args == ["files"]:
        return check_files(shrink)
    if args == ["clippy"] and not sys.stdin.isatty():
        return check_clippy(shrink)
    if args == ["clippy"]:
        # Shrinking needs a fresh clippy run, which check.sh knows how to do
        command = [str(ROOT / "check.sh"), "clippy"] + (["--shrink"] if shrink else [])
        return subprocess.run(command).returncode
    print(__doc__.strip(), file=sys.stderr)
    return 0 if args in (["-h"], ["--help"]) else 2


if __name__ == "__main__":
    sys.exit(main())
