#!/usr/bin/env python3
"""An MCP server, on standard input and output, for install.py.

    python3 kindle/install_mcp.py

Tools: kindle_check, kindle_install, kindle_restore. Standard library only.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install  # noqa: E402

PROTOCOL = "2025-06-18"
ASK = (
    "First call it without confirm: it then changes nothing and returns the plan. "
    "Show the plan to the person, ask them, and set confirm=true only after their clear yes."
)


def schema(properties, required=()):
    return {"type": "object", "properties": properties, "required": list(required),
            "additionalProperties": False}


YES = {"type": "boolean", "description": "The person has agreed to the plan."}
UNTESTED = {"type": "boolean",
            "description": "The person accepts a Kindle that is not tested."}
TOOLS = [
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
            {"package": {"type": "string",
                         "description": "A release zip or package folder. Leave out "
                                        "to download."},
             "release": {"type": "string",
                         "description": "With confirm: the release the plan named."},
             "pre": {"type": "boolean", "description": "Take pre-releases too."},
             "confirm": YES, "untested_model": UNTESTED},
        ),
    },
    {
        "name": "kindle_restore",
        "description": "Puts back what a backup holds. Reading data is replaced only "
                       "with data=true. " + ASK,
        "inputSchema": schema(
            {"backup": {"type": "string", "description": "The backup folder."},
             "confirm": YES, "data": {"type": "boolean"}, "untested_model": UNTESTED},
            ["backup"],
        ),
    },
]


def call(name, arguments):
    # Only a real true counts, not "yes" or 1.
    flag = lambda key: arguments.get(key) is True
    if name == "kindle_check":
        return install.report(install.check())
    if name == "kindle_install":
        text = lambda key: str(arguments[key]) if arguments.get(key) else None
        return install.install(text("package"), yes=flag("confirm"), pre=flag("pre"),
                               release=text("release"),
                               untested_model=flag("untested_model"))
    if name == "kindle_restore":
        return install.restore(str(arguments["backup"]), yes=flag("confirm"),
                               data=flag("data"), untested_model=flag("untested_model"))
    raise install.Problem(f"There is no tool {name}.")


def answer(message):
    """The reply to one message, or None if it needs none."""
    if not isinstance(message, dict) or "id" not in message or "method" not in message:
        return None
    method, params = message["method"], message.get("params") or {}
    reply = {"jsonrpc": "2.0", "id": message["id"]}
    if method == "initialize":
        reply["result"] = {
            "protocolVersion": params.get("protocolVersion") or PROTOCOL,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "kashkol-kindle", "version": "0.1.0"},
        }
    elif method == "ping":
        reply["result"] = {}
    elif method == "tools/list":
        reply["result"] = {"tools": TOOLS}
    elif method == "tools/call":
        failed = False
        try:
            text = call(params.get("name"), params.get("arguments") or {})
        except install.Problem as problem:
            text, failed = str(problem), True
        except KeyError as missing:
            text, failed = f"The argument {missing} is missing.", True
        except (OSError, subprocess.CalledProcessError) as error:
            text, failed = f"Stopped: {error}", True
        reply["result"] = {"content": [{"type": "text", "text": text}], "isError": failed}
    else:
        reply["error"] = {"code": -32601, "message": f"Unknown method {method}"}
    return reply


def main():
    for line in sys.stdin:
        try:
            reply = answer(json.loads(line))
        except ValueError:
            reply = {"jsonrpc": "2.0", "id": None,
                     "error": {"code": -32700, "message": "Not JSON"}}
        if reply is not None:
            print(json.dumps(reply), flush=True)


if __name__ == "__main__":
    main()
