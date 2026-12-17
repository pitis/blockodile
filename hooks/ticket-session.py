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
    "description": "Report a completed worktree change and wait for review or build feedback, or report a blocker.",
    "inputSchema": {
        "type": "object",
        "properties": {"ready": {"type": "boolean"}, "blocked": {"type": "string"}},
        "additionalProperties": False,
    },
}


def exchange(args):
    # Serial calls, one private mailbox per worker. Only the host can send follow-ups.
    if not isinstance(args, dict):
        return "Send ready=true after editing, or a blocked reason."
    ready = set(args) == {"ready"} and args["ready"] is True
    blocked = set(args) == {"blocked"} and isinstance(args["blocked"], str) and args["blocked"].strip()
    if not (ready or blocked):
        return "Send ready=true after editing, or a blocked reason."
    payload = json.dumps(args, ensure_ascii=False)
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
