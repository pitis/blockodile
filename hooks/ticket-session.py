"""One stdio MCP tool. The parent worker owns all repository and policy decisions."""
import json
import os
from pathlib import Path
import sys
import time

folder = Path(sys.argv[1])
parent = os.getppid()
tool = {
    "name": "ticket",
    "description": "Read tracked files, submit exact edits, or report a blocker. Use one operation per call. Wait for review or build feedback after submitting.",
    "inputSchema": {
        "type": "object",
        "properties": {
            "read": {"type": "array", "items": {"type": "string"}, "maxItems": 40},
            "focus": {"type": "object", "description": "Map tracked paths to literal search terms for contextual excerpts.",
                      "additionalProperties": {"type": "array", "items": {"type": "string"}, "maxItems": 12}},
            "lines": {"type": "array", "items": {"type": "integer", "minimum": 1},
                      "minItems": 2, "maxItems": 2, "description": "Optional inclusive [first, last] for one read path."},
            "blocked": {"type": "string"},
            "edits": {"type": "array", "maxItems": 100, "items": {
                "type": "object", "required": ["path", "old", "new"],
                "properties": {key: {"type": "string"} for key in ("path", "old", "new")},
                "additionalProperties": False,
            }},
        },
        "additionalProperties": False,
    },
}


def exchange(args):
    # Serial calls, one private mailbox per worker. Only the host can send follow-ups.
    payload = json.dumps(args, ensure_ascii=False)
    if not isinstance(args, dict) or set(args) not in ({"read"}, {"read", "lines"}, {"focus"}, {"edits"}, {"blocked"}):
        return "Choose exactly one of read, focus, edits or blocked."
    if len(payload.encode()) > 500000:
        return "Request exceeds 500000 bytes."
    pending = folder / "pending"
    pending.write_text(payload)
    pending.replace(folder / "request")
    reply = folder / "reply"
    while not reply.exists():
        if not folder.exists() or os.getppid() != parent:
            sys.exit(0)
        time.sleep(0.1)
    text = reply.read_text()
    reply.unlink()
    return text


for line in sys.stdin:
    msg = json.loads(line)
    if "id" not in msg:
        continue
    method = msg.get("method")
    params = msg.get("params", {})
    response = {"jsonrpc": "2.0", "id": msg["id"]}
    if method == "initialize":
        response["result"] = {"protocolVersion": params["protocolVersion"], "capabilities": {"tools": {}},
                              "serverInfo": {"name": "blockodile", "version": "1"}}
    elif method == "tools/list":
        response["result"] = {"tools": [tool]}
    elif method == "tools/call" and params.get("name") == "ticket":
        response["result"] = {"content": [{"type": "text", "text": exchange(params.get("arguments"))}]}
    elif method == "ping":
        response["result"] = {}
    else:
        response["error"] = {"code": -32601, "message": "Method not found"}
    print(json.dumps(response), flush=True)
