"""Shared helpers: Pivxel HTTP client, call proxy (doc forcing, path confinement,
call limits, logging) and a tiny stdio MCP server loop."""
import json
import os
import sys
import threading
import time
import urllib.request

DEFAULT_URL = "http://127.0.0.1:3847/mcp"
HERE = os.path.dirname(os.path.abspath(__file__))


def http_rpc(url, method, params=None, timeout=60):
    """POST one JSON-RPC request to Pivxel and return the decoded response."""
    body = {"jsonrpc": "2.0", "id": 1, "method": method}
    if params is not None:
        body["params"] = params
    req = urllib.request.Request(
        url,
        data=json.dumps(body).encode("utf-8"),
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def fetch_tools(url=DEFAULT_URL):
    resp = http_rpc(url, "tools/list")
    return resp["result"]["tools"]


def http_call_tool(url, name, args, timeout=120):
    """Call one Pivxel tool. Returns an MCP-style {"content": [...], "isError": bool}."""
    try:
        resp = http_rpc(url, "tools/call", {"name": name, "arguments": args}, timeout=timeout)
    except Exception as exc:  # network trouble
        return text_result("Pivxel request failed: %s" % exc, True)
    if "error" in resp:
        return text_result("Error %s: %s" % (resp["error"].get("code"), resp["error"].get("message")), True)
    res = resp.get("result", {})
    return {"content": res.get("content", []), "isError": bool(res.get("isError"))}


def text_result(text, is_error=False):
    return {"content": [{"type": "text", "text": text}], "isError": is_error}


def result_text(res):
    return "\n".join(c.get("text", "") for c in res.get("content", []) if c.get("type") == "text")


def parse_result(res):
    """MCP result -> python value (parsed JSON when possible)."""
    text = result_text(res)
    try:
        val = json.loads(text)
    except ValueError:
        val = text
    images = [c for c in res.get("content", []) if c.get("type") == "image"]
    if images:
        return {"result": val, "images_omitted": len(images)}
    return val


class PathError(Exception):
    pass


def confine_path(path, out_dir):
    """Resolve path (relative paths are relative to out_dir); must stay inside out_dir."""
    root = os.path.realpath(out_dir)
    p = path if os.path.isabs(path) else os.path.join(root, path)
    real = os.path.realpath(p)
    if real != root and not real.startswith(root + os.sep):
        raise PathError("Path '%s' is outside the allowed output directory %s" % (path, root))
    return real


def confine_args(args, out_dir):
    out = dict(args)
    for k, v in args.items():
        if (k == "path" or k.endswith("_path")) and isinstance(v, str):
            out[k] = confine_path(v, out_dir)
    return out


class CallLog:
    """Append-only JSONL log, thread safe. path may be None."""

    def __init__(self, path=None):
        self.path = path
        self.lock = threading.Lock()

    def write(self, entry):
        if not self.path:
            return
        entry = dict(entry, t=time.time())
        with self.lock:
            with open(self.path, "a", encoding="utf-8") as fh:
                fh.write(json.dumps(entry) + "\n")


class PivxelProxy:
    """Calls Pivxel with doc forced and paths confined. transport(name, args) is
    injectable for tests; the default talks HTTP."""

    def __init__(self, doc, out_dir, url=DEFAULT_URL, log=None, transport=None, max_calls=None):
        self.doc = doc
        self.out_dir = out_dir
        self.url = url
        self.log = log or CallLog(None)
        self.transport = transport or (lambda n, a: http_call_tool(url, n, a))
        self.max_calls = max_calls
        self.calls = 0
        self.errors = 0

    def call(self, name, args):
        t0 = time.time()
        args = dict(args or {})
        try:
            if self.max_calls is not None and self.calls >= self.max_calls:
                raise PathError("call limit of %d exceeded" % self.max_calls)
            args = confine_args(args, self.out_dir)
            args["doc"] = self.doc
            self.calls += 1
            res = self.transport(name, args)
        except PathError as exc:
            res = text_result(str(exc), True)
            self.calls += 1
        if res.get("isError"):
            self.errors += 1
        self.log.write({
            "type": "pivxel_call", "tool": name, "ok": not res.get("isError"),
            "ms": int((time.time() - t0) * 1000),
            "error": result_text(res)[:300] if res.get("isError") else None,
        })
        return res


def serve_stdio(server_name, tools_fn, call_fn, instream=None, outstream=None):
    """Newline-delimited JSON-RPC 2.0 MCP server. tools_fn() -> list of tool defs,
    call_fn(name, args) -> MCP result dict."""
    instream = instream or sys.stdin
    outstream = outstream or sys.stdout

    def send(obj):
        outstream.write(json.dumps(obj) + "\n")
        outstream.flush()

    for line in instream:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        if not isinstance(msg, dict) or "id" not in msg or "method" not in msg:
            continue  # notifications and responses are ignored
        mid, method, params = msg["id"], msg["method"], msg.get("params") or {}
        if method == "initialize":
            send({"jsonrpc": "2.0", "id": mid, "result": {
                "protocolVersion": params.get("protocolVersion", "2024-11-05"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": server_name, "version": "1.0"},
            }})
        elif method == "ping":
            send({"jsonrpc": "2.0", "id": mid, "result": {}})
        elif method == "tools/list":
            send({"jsonrpc": "2.0", "id": mid, "result": {"tools": tools_fn()}})
        elif method == "tools/call":
            try:
                res = call_fn(params.get("name"), params.get("arguments") or {})
            except Exception as exc:
                res = text_result("Internal error: %s" % exc, True)
            send({"jsonrpc": "2.0", "id": mid, "result": res})
        else:
            send({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": "Method not found: %s" % method}})
