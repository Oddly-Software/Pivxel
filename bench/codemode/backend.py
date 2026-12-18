"""Tool backends shared by the stdio MCP servers and the local-model driver.

mode "mcp": the Pivxel tools (doc stripped, forced by the host).
mode "py" / "ts": a single run_python / run_typescript tool (Code Mode).
"""
import copy
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen_api  # noqa: E402
import sandbox  # noqa: E402
from common import (DEFAULT_URL, CallLog, PivxelProxy, fetch_tools,  # noqa: E402
                    http_call_tool, text_result)

RUN_TOOLS = {"py": "run_python", "ts": "run_typescript"}

PY_INSTRUCTIONS = (
    "Run Python 3 code that draws in Pivxel. The code runs in a sandbox with no network and no files; "
    "print() output is returned to you. All functions below are already imported (call them directly "
    "with keyword arguments, e.g. fill_rect(x=0, y=0, w=4, h=4, hex='#D97757')); each returns the parsed JSON "
    "result and raises PivxelError on failure. The standard library (math, itertools, ...) is available. "
    "A single script can make many calls. The canvas/document is already selected; do not pass doc. "
    "File paths for save/export must be inside the output directory given in the task.\n\n"
    "API (name(params) - description):\n"
)
TS_INSTRUCTIONS = (
    "Run TypeScript code (Deno) that draws in Pivxel. The code runs in a sandbox with no network and no files; "
    "console.log output is returned to you. All functions below are already in scope (do not import; use await; "
    "each takes one object argument, e.g. await fillRect({x: 0, y: 0, w: 4, h: 4, hex: '#D97757'})); each resolves "
    "to the parsed JSON result and throws PivxelError on failure. Top-level await works. "
    "A single script can make many calls. The canvas/document is already selected; do not pass doc. "
    "File paths for save/export must be inside the output directory given in the task.\n\n"
    "API (name({params}) - description):\n"
)


class Backend:
    def __init__(self, mode, doc, out_dir, url=DEFAULT_URL, log_path=None, api_dir=None, tools=None,
                 timeout=60, transport=None):
        if mode not in ("mcp", "py", "ts"):
            raise ValueError("mode must be mcp, py or ts")
        self.mode, self.doc, self.out_dir, self.url, self.timeout = mode, doc, out_dir, url, timeout
        self.log = CallLog(log_path)
        self.transport = transport
        self._tools = tools
        self.api_dir = api_dir
        self.proxy = PivxelProxy(doc, out_dir, url=url, log=self.log, transport=transport)
        self.tool_calls = 0
        self.tool_errors = 0

    def pivxel_tools(self):
        if self._tools is None:
            self._tools = fetch_tools(self.url)
        return self._tools

    # ---- tool definitions shown to the model
    def tool_defs(self):
        if self.mode == "mcp":
            out = []
            for t in self.pivxel_tools():
                t = copy.deepcopy(t)
                sch = t.get("inputSchema") or {}
                sch.get("properties", {}).pop("doc", None)
                if "required" in sch:
                    sch["required"] = [r for r in sch["required"] if r != "doc"]
                out.append(t)
            return out
        tools = self.pivxel_tools()
        if self.mode == "py":
            desc = PY_INSTRUCTIONS + gen_api.summary_py(tools)
        else:
            desc = TS_INSTRUCTIONS + gen_api.summary_ts(tools)
        return [{"name": RUN_TOOLS[self.mode], "description": desc,
                 "inputSchema": {"type": "object", "properties": {"code": {
                     "type": "string", "description": "The %s source code to run." % (
                         "Python" if self.mode == "py" else "TypeScript")}}, "required": ["code"]}}]

    # ---- execution
    def call(self, name, args):
        """Execute a model-facing tool call. Returns an MCP-style result dict."""
        self.tool_calls += 1
        if self.mode == "mcp":
            res = self.proxy.call(name, args)
            ok = not res.get("isError")
            self.log.write({"type": "tool_call", "tool": name, "ok": ok})
        else:
            if name != RUN_TOOLS[self.mode]:
                res = text_result("Unknown tool: %s" % name, True)
            elif not isinstance(args.get("code"), str):
                res = text_result("Missing required string argument 'code'", True)
            else:
                api_dir = sandbox.ensure_api(self.api_dir, self.url, self._tools)
                self.api_dir = api_dir
                r = sandbox.run_code(self.mode, args["code"], self.doc, timeout=self.timeout,
                                     out_dir=self.out_dir, api_dir=api_dir, url=self.url,
                                     proxy=self.proxy)
                res = text_result(sandbox.format_result(r), bool(r["error"]))
                self.log.write({"type": "tool_call", "tool": name, "ok": not r["error"],
                                "inner_calls": len(r["calls"]), "duration": r["duration"]})
                if r["error"]:
                    self.tool_errors += 1
                return res
            self.log.write({"type": "tool_call", "tool": name, "ok": False})
        if res.get("isError"):
            self.tool_errors += 1
        return res

    # ---- harness helpers (not visible to the model)
    def setup(self, width=32, height=32):
        res = http_call_tool(self.url, "create_canvas", {"width": width, "height": height, "doc": self.doc}) \
            if self.transport is None else self.transport("create_canvas", {"width": width, "height": height, "doc": self.doc})
        if res.get("isError"):
            raise RuntimeError("could not create canvas: %s" % res["content"][0].get("text"))

    def teardown(self):
        try:
            if self.transport is None:
                http_call_tool(self.url, "close_document", {"doc": self.doc})
        except Exception:
            pass
