#!/usr/bin/env python3
"""An MCP server, on standard input and output, for install.py.

    python3 kindle/install_mcp.py

Tools: kindle_check, kindle_install, kindle_restore. Standard library only.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path
from typing import TYPE_CHECKING, Final

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install
from kashkol_package import Problem, json_object

if TYPE_CHECKING:
    from collections.abc import Sequence

PROG: Final = "install_mcp.py"
VERSION: Final = "0.1.0"
PROTOCOL: Final = "2025-06-18"
ASK: Final = (
    "First call it without confirm: it then changes nothing and returns the plan. "
    "Always show the person the plan and the model that was found, and ask them to confirm "
    "that model, also for a Paperwhite 4. Say if it is experimental. Set confirm=true and "
    "model to that name only after their clear yes. If the model is not known, ask the "
    "person which one it is: never guess."
)


def schema(properties: dict[str, object], required: Sequence[str] = ()) -> dict[str, object]:
    """The JSON Schema of a tool's arguments."""
    return {
        "type": "object",
        "properties": properties,
        "required": list(required),
        "additionalProperties": False,
    }


def described(kind: str, text: str) -> dict[str, object]:
    """One argument of a tool."""
    return {"type": kind, "description": text}


YES: Final = described("boolean", "The person has agreed to the plan.")
MODEL: Final = described(
    "string", "With confirm: the exact model name that the person confirmed, as kindle_check says."
)
TOOLS: Final = (
    {
        "name": "kindle_check",
        "description": "Looks at the Kindle connected with USB and changes nothing. "
        "Stop if it reports a PROBLEM. Never jailbreak a Kindle.",
        "inputSchema": schema({}),
    },
    {
        "name": "kindle_install",
        "description": "Copies Kashkol to the Kindle, after a backup on this computer. "
        "Without 'package' it downloads the newest release from GitHub. " + ASK,
        "inputSchema": schema(
            {
                "package": described(
                    "string", "A release zip or package folder. Leave out to download."
                ),
                "release": described("string", "With confirm: the release the plan named."),
                "pre": described("boolean", "Take pre-releases too."),
                "confirm": YES,
                "model": MODEL,
            }
        ),
    },
    {
        "name": "kindle_restore",
        "description": "Puts back what a backup holds. Reading data is replaced only "
        "with data=true. " + ASK,
        "inputSchema": schema(
            {
                "backup": described("string", "The backup folder."),
                "confirm": YES,
                "data": {"type": "boolean"},
                "model": MODEL,
            },
            ["backup"],
        ),
    },
)


def call(name: object, arguments: dict[str, object]) -> str:
    """Runs one tool and returns its text."""

    def flag(key: str) -> bool:
        # Only a real true counts, not "yes" or 1.
        return arguments.get(key) is True

    def text(key: str) -> str | None:
        return str(arguments[key]) if arguments.get(key) else None

    def model() -> str | None:
        confirmed = text("model")
        if flag("confirm") and confirmed is None:
            raise Problem(
                "Ask the person to confirm the model that kindle_check found, then pass its "
                "exact name as model. Nothing was changed."
            )
        return confirmed

    if name == "kindle_check":
        return install.report(install.check())
    if name == "kindle_install":
        return install.install(
            text("package"),
            yes=flag("confirm"),
            pre=flag("pre"),
            release=text("release"),
            model=model(),
        )
    if name == "kindle_restore":
        return install.restore(
            str(arguments["backup"]),
            yes=flag("confirm"),
            data=flag("data"),
            model=model(),
        )
    raise Problem(f"There is no tool {name}.")


def object_or_empty(value: object) -> dict[str, object]:
    """`value` if it is a JSON object, else an empty one."""
    try:
        return json_object(value)
    except ValueError:
        return {}


def tool_result(params: dict[str, object]) -> dict[str, object]:
    """The result of tools/call, with a failure told in its text."""
    failed = True
    try:
        text = call(params.get("name"), object_or_empty(params.get("arguments")))
        failed = False
    except Problem as problem:
        text = str(problem)
    except KeyError as missing:
        text = f"The argument {missing} is missing."
    except (OSError, subprocess.CalledProcessError) as error:
        text = f"Stopped: {error}"
    return {"content": [{"type": "text", "text": text}], "isError": failed}


def answer(message: object) -> dict[str, object] | None:
    """The reply to one message, or None if it needs none."""
    request = object_or_empty(message)
    if "id" not in request or "method" not in request:
        return None
    method, params = request["method"], object_or_empty(request.get("params"))
    reply: dict[str, object] = {"jsonrpc": "2.0", "id": request["id"]}
    if method == "initialize":
        reply["result"] = {
            "protocolVersion": params.get("protocolVersion") or PROTOCOL,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "kashkol-kindle", "version": VERSION},
        }
    elif method == "ping":
        reply["result"] = {}
    elif method == "tools/list":
        reply["result"] = {"tools": TOOLS}
    elif method == "tools/call":
        reply["result"] = tool_result(params)
    else:
        reply["error"] = {"code": -32601, "message": f"Unknown method {method}"}
    return reply


def serve() -> None:
    """Answers one message per line until the input ends or nobody listens."""
    for line in sys.stdin:
        try:
            message: object = json.loads(line)
        except ValueError:
            error = {"code": -32700, "message": "Not JSON"}
            reply: dict[str, object] | None = {"jsonrpc": "2.0", "id": None, "error": error}
        else:
            reply = answer(message)
        if reply is not None and not install.emit(json.dumps(reply)):
            return


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description="An MCP server for install.py. It reads JSON-RPC messages, one per\n"
        "line, from standard input and writes the replies to standard output.",
        epilog=f"example: python3 {PROG}  (an MCP client starts it)",
    )
    parser.add_argument("--version", action="version", version=f"{PROG} {VERSION}")
    try:
        parser.parse_args(argv)
        serve()
    except KeyboardInterrupt as stop:
        if str(stop):  # The Kindle was being changed.
            print(f"{PROG}: {stop}", file=sys.stderr)
        return 130
    finally:
        install.emit()
    return 0


if __name__ == "__main__":
    sys.exit(main())
