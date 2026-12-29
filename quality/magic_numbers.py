#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The unnamed numbers in Rust and Swift code, for limits.py numbers.

A number is named where it stands in a const or static of Rust, or in a static
let, or a let at the top of a file or of a type, of Swift. Not counted either:
0, 1 and 2, the index in `a[3]` and `a.3`, enum discriminants, attributes,
strings, characters, comments, Rust's test items, `extern` blocks and
`#[repr(C)]` items.

Not named magic.py or numbers.py: the second would hide Python's own module.
"""

from __future__ import annotations

import re
from collections.abc import Sequence
from typing import Final, NamedTuple

# 0, 1 and 2 say what they are
PLAIN: Final = frozenset({0.0, 1.0, 2.0})


class Token(NamedTuple):
    """A word, number or sign of the code. Strings and comments are left out."""

    kind: str  # "number", "word", "other" (a literal) or "sign"
    text: str
    line: int


class Number(NamedTuple):
    """A number with no name, as it is written."""

    line: int
    text: str


class SourceError(ValueError):
    """The code cannot be read."""


RUST: Final = re.compile(
    r"""
    (?P<skip> \s+ | //[^\n]* )
  | (?P<block> /\* )
  | (?P<raw> [bc]?r(?P<hashes>\#*)" )
  | (?P<other> [bc]?"[^"\\]*(?:\\.[^"\\]*)*"
             | b?'(?:\\(?:u\{[^}]*\}|.)[^'\n]*|[^\\'\n])'
             | '\w+ )
  | (?P<number> 0[xob]\w+
              | \d[\d_]*(?:\.\d[\d_]*|\.(?![.\w]))?(?:[eE][+-]?\d[\d_]*)?\w* )
  | (?P<word> (?:r\#)?[^\W\d]\w* )
  | (?P<sign> \.\.=|\.\.\.|\.\.|::|->|=>|==|!=|<=|>=|&&|\|\||. )
    """,
    re.VERBOSE | re.DOTALL,
)

SWIFT: Final = re.compile(
    r"""
    (?P<skip> \s+ | //[^\n]* )
  | (?P<block> /\* )
  | (?P<string> (?P<hashes>\#*)(?P<quotes>\"\"\"|") )
  | (?P<other> (?P<pounds>\#+)/.*?/(?P=pounds) )
  | (?P<number> 0x[0-9a-fA-F_]+(?:\.[0-9a-fA-F_]+)?(?:[pP][+-]?\d+)?
              | 0[ob][0-7_]+
              | \d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d[\d_]*)? )
  | (?P<word> \$\w+ | `\w+` | [^\W\d]\w* )
  | (?P<sign> \.\.<|\.\.\.|===|!==|==|!=|<=|>=|&&|\|\||->|\?\?|\+=|-=|\*=|/=|. )
    """,
    re.VERBOSE | re.DOTALL,
)

# A Swift regex written /so/, where an expression starts
BARE_REGEX: Final = re.compile(r"/(?![/*\s])(?:\\.|[^/\\\n])+/")
REGEX_AFTER: Final = frozenset({"", "(", "=", ":", ",", "{"})
COMMENT_EDGE: Final = re.compile(r"/\*|\*/")
DIGITS: Final = re.compile(r"\d+")


class Lexer:
    """Cuts Rust or Swift code into tokens."""

    def __init__(self, source: str, swift: bool) -> None:
        """Prepares to read `source`."""
        self.source = source
        self.swift = swift
        self.pattern = SWIFT if swift else RUST
        self.tokens: list[Token] = []
        self.pos = 0
        self.line = 1

    def move(self, end: int) -> None:
        """Goes on to `end`, counting the lines passed."""
        self.line += self.source.count("\n", self.pos, end)
        self.pos = end

    def add(self, kind: str, end: int) -> None:
        """A token from here to `end`."""
        self.tokens.append(Token(kind, self.source[self.pos : end], self.line))
        self.move(end)

    def last(self) -> str:
        """The text of the token before."""
        return self.tokens[-1].text if self.tokens else ""

    def comment(self) -> None:
        """Passes a block comment, which may hold others."""
        depth = 0
        for edge in COMMENT_EDGE.finditer(self.source, self.pos):
            depth += 1 if edge[0] == "/*" else -1
            if depth == 0:
                self.move(edge.end())
                return
        raise SourceError(f"line {self.line}: a comment has no end")

    def swift_string(self, hashes: str, quotes: str) -> None:
        """Passes a string; what it puts into itself is code."""
        self.tokens.append(Token("other", quotes, self.line))
        self.move(self.pos + len(hashes) + len(quotes))
        end = re.escape(quotes + hashes)
        escape = re.escape("\\" + hashes)
        inside = re.compile(rf"(?P<end>{end})|{escape}(?P<put>\()|{escape}.", re.DOTALL)
        while True:
            match = inside.search(self.source, self.pos)
            if not match:
                raise SourceError(f"line {self.line}: a string has no end")
            self.move(match.end())
            if match["end"]:
                return
            if match["put"]:
                self.code(in_string=True)

    def code(self, in_string: bool = False) -> None:
        """Reads to the end, or to the ")" that goes back into a string."""
        depth = 0
        source, length = self.source, len(self.source)
        while self.pos < length:
            if self.swift and source[self.pos] == "/" and self.last() in REGEX_AFTER:
                regex = BARE_REGEX.match(source, self.pos)
                if regex:
                    self.add("other", regex.end())
                    continue
            # The field of a tuple: x.0.1 is not x and 0.1
            field = DIGITS.match(source, self.pos) if self.last() == "." else None
            if field:
                self.add("number", field.end())
                continue
            match = self.pattern.match(source, self.pos)
            if not match:  # pragma: no cover - "sign" takes any character
                raise SourceError(f"line {self.line}: cannot be read")
            kind = match.lastgroup
            if kind == "skip":
                self.move(match.end())
            elif kind == "block":
                self.comment()
            elif kind == "raw":
                end = source.find('"' + match["hashes"], match.end())
                if end < 0:
                    raise SourceError(f"line {self.line}: a string has no end")
                self.add("other", end + 1 + len(match["hashes"]))
            elif kind == "string":
                self.swift_string(match["hashes"], match["quotes"])
            elif kind in ("number", "word", "other"):
                self.add(kind, match.end())
            else:
                if in_string:
                    if match[0] == ")" and depth == 0:
                        self.move(match.end())
                        return
                    depth += {"(": 1, ")": -1}.get(match[0], 0)
                self.add("sign", match.end())


def tokens_of(source: str, swift: bool = False) -> list[Token]:
    """The tokens of Rust or Swift code."""
    lexer = Lexer(source, swift)
    lexer.code()
    return lexer.tokens


def value(literal: str, swift: bool) -> float:
    """What a number's text means; Rust's suffix is left aside."""
    text = literal.replace("_", "").lower()
    base = {"0x": 16, "0o": 8, "0b": 2}.get(text[:2])
    if base:
        if swift and ("p" in text or "." in text):
            return float.fromhex(text)
        digits = re.match("[0-9a-f]+" if base == 16 else "[0-7]+", text[2:])
        return float(int(digits[0], base)) if digits else 0.0
    decimal = re.match(r"\d+(?:\.\d*)?(?:e[+-]?\d+)?", text)
    return float(decimal[0]) if decimal else 0.0


OPENERS: Final = {"(": ")", "[": "]", "{": "}"}
CLOSERS: Final = frozenset(OPENERS.values())


class Code:
    """Tokens with their brackets paired."""

    def __init__(self, tokens: Sequence[Token]) -> None:
        """Pairs the brackets."""
        self.tokens = tokens
        self.texts = [token.text if token.kind != "other" else '""' for token in tokens]
        # So that a look ahead needs no test of the length
        self.texts += ["", ""]
        self.close: dict[int, int] = {}
        self.named = bytearray(len(tokens))
        opened: list[int] = []
        for i, text in enumerate(self.texts):
            if text in OPENERS:
                opened.append(i)
            elif text in CLOSERS and opened:
                self.close[opened.pop()] = i

    def end_of(self, i: int) -> int:
        """The bracket that closes the one at `i`."""
        return self.close.get(i, len(self.tokens) - 1)

    def leave_out(self, first: int, last: int) -> None:
        """Counts nothing from `first` to `last`."""
        last = min(last, len(self.tokens) - 1)
        if last >= first:
            self.named[first : last + 1] = b"\1" * (last + 1 - first)

    def seek(self, i: int, stops: tuple[str, ...]) -> int:
        """The first of `stops` from `i` on outside brackets, or the closer around."""
        texts = self.texts
        while i < len(self.tokens):
            text = texts[i]
            if text in stops or text in CLOSERS:
                return i
            i = self.end_of(i) + 1 if text in OPENERS else i + 1
        return i

    def index(self, i: int) -> bool:
        """Whether the number at `i` is alone in the brackets of an index."""
        texts = self.texts
        if i < 2 or texts[i - 1] != "[" or texts[i + 1] != "]":
            return False
        before = self.tokens[i - 2]
        if before.kind == "word":
            return before.text not in ("in", "return", "else", "mut", "match", "case", "break")
        return before.text in (")", "]", "?") and texts[i - 3] != "#"

    def numbers(self, swift: bool) -> list[Number]:
        """The numbers that have no name."""
        return [
            Number(token.line, token.text)
            for i, token in enumerate(self.tokens)
            if token.kind == "number"
            and not self.named[i]
            and value(token.text, swift) not in PLAIN
            and self.texts[i - 1] != "."
            and not self.index(i)
        ]


ITEMS: Final = frozenset(
    "mod fn impl struct enum union use const static trait type extern macro_rules".split()
)
# What may stand before the word const or static of an item
BEFORE_CONST: Final = frozenset({"", ";", "{", "}", "]", ")", "pub"})


def is_test(attribute: Sequence[str]) -> bool:
    """Whether the words in #[ ] put what follows into tests only."""
    words = "".join(attribute)
    return words == "test" or words.startswith(("cfg(test", "cfg(all(test"))


def item_end(code: Code, i: int) -> int:
    """The last token of what an attribute at `i` - 1 belongs to."""
    texts = code.texts
    while texts[i] == "#" and texts[i + 1] == "[":
        i = code.end_of(i + 1) + 1
    word = i
    while texts[word] in ("pub", "unsafe", "async", "("):
        word = code.end_of(word) + 1 if texts[word] == "(" else word + 1
    # A field, a match arm or a statement may end with a comma
    stops = (";", "{") if texts[word] in ITEMS else (";", "{", ",")
    end = code.seek(i, stops)
    if texts[end] == "{":
        return code.end_of(end)
    return end - 1 if texts[end] in CLOSERS else end


def rust_attribute(code: Code, i: int) -> None:
    """Leaves out an attribute at `i`, and a test or C item under it."""
    inner = code.texts[i + 1] == "!"
    start = i + 2 if inner else i + 1
    if code.texts[start] != "[":
        return
    end = code.end_of(start)
    code.leave_out(i, end)
    words = code.texts[start + 1 : end]
    if is_test(words):
        code.leave_out(end + 1, len(code.tokens) if inner else item_end(code, end + 1))
    elif words == ["repr", "(", "C", ")"]:
        code.leave_out(end + 1, item_end(code, end + 1))


def rust_const(code: Code, i: int) -> None:
    """Leaves out the const or static item at `i`, if it is one."""
    texts = code.texts
    name = i + 2 if texts[i + 1] == "mut" else i + 1
    # Not `*const u8`, `const fn`, `const {` or the `const N: usize` of generics
    if texts[name + 1] == ":" and (i == 0 or texts[i - 1] in BEFORE_CONST):
        code.leave_out(i, code.seek(name + 2, (";",)))


def rust_enum(code: Code, i: int) -> None:
    """Leaves out the discriminants of the enum at `i`."""
    brace = code.seek(i + 1, ("{", ";"))
    if code.texts[brace] != "{":
        return
    end = code.end_of(brace)
    at = code.seek(brace + 1, ("=",))
    while at < end:
        after = code.seek(at + 1, (",",))
        code.leave_out(at, after - 1)
        at = code.seek(after, ("=",))


def rust_numbers(source: str) -> list[Number]:
    """The unnamed numbers of a Rust file."""
    code = Code(tokens_of(source))
    texts = code.texts
    for i in range(len(code.tokens)):
        text = texts[i]
        if code.named[i]:
            continue
        if text == "#":
            rust_attribute(code, i)
        elif text in ("const", "static"):
            rust_const(code, i)
        elif text == "enum":
            rust_enum(code, i)
        elif text == "extern":
            brace = (
                i + 2
                if code.tokens[i + 1 : i + 2] and code.tokens[i + 1].kind == "other"
                else i + 1
            )
            if texts[brace] == "{":
                code.leave_out(brace, code.end_of(brace))
    return code.numbers(swift=False)


TYPES: Final = frozenset({"class", "struct", "enum", "extension", "actor", "protocol"})
# A line that ends or starts with one of these goes on
GOES_ON: Final = frozenset(
    "= + - * / % , : ? ?? && || == != < > <= >= . .. ..< ... -> += -= *= /= & |".split()
)
STARTS_ON: Final = GOES_ON - {"-", "..", "..<", "..."}


def swift_statement_end(code: Code, i: int) -> int:
    """The last token of the statement that goes on at `i`."""
    texts, tokens = code.texts, code.tokens
    last = i
    while i < len(tokens):
        text = texts[i]
        if text == ";" or text in CLOSERS:
            break
        new_line = tokens[i].line > tokens[last].line
        if new_line and texts[last] not in GOES_ON and text not in STARTS_ON:
            break
        last = code.end_of(i) if text in OPENERS else i
        i = last + 1
    return last


def is_version(sign: str, word: str) -> bool:
    """Whether these start @available(macOS 14, *), #available or another attribute."""
    return sign == "@" or (sign == "#" and word in ("available", "unavailable"))


def swift_numbers(source: str) -> list[Number]:
    """The unnamed numbers of a Swift file."""
    code = Code(tokens_of(source, swift=True))
    texts = code.texts
    # The kind of each open brace, after that of the file: "" is a body of code
    scopes = ["file"]
    opening = ""
    for i in range(len(code.tokens)):
        text = texts[i]
        if text in TYPES and texts[i - 1] != "." and texts[i + 1] not in ("func", "var", "let"):
            opening = text
        elif text == "{":
            scopes.append(opening)
            opening = ""
        elif text == "}" and len(scopes) > 1:
            scopes.pop()
        elif code.named[i]:
            continue
        elif (text == "let" and (scopes[-1] or texts[i - 1] == "static")) or (
            text == "case" and scopes[-1] == "enum"
        ):
            code.leave_out(i, swift_statement_end(code, i + 1))
        elif texts[i + 2] == "(" and is_version(text, texts[i + 1]):
            code.leave_out(i, code.end_of(i + 2))
    return code.numbers(swift=True)
