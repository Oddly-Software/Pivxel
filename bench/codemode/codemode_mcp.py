#!/usr/bin/env python3
"""stdio MCP server exposing ONE Code Mode tool (run_python or run_typescript)."""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from backend import Backend  # noqa: E402
from common import DEFAULT_URL, serve_stdio  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--lang", required=True, choices=["py", "ts"])
    ap.add_argument("--doc", required=True)
    ap.add_argument("--out-dir", required=True)
    ap.add_argument("--log", help="JSONL call log")
    ap.add_argument("--api-dir", help="directory with generated pivxel_api.* (default: bench/codemode/generated)")
    ap.add_argument("--url", default=DEFAULT_URL)
    ap.add_argument("--tools-json", help="use this tools/list JSON instead of fetching from Pivxel (tests)")
    ap.add_argument("--timeout", type=int, default=60)
    a = ap.parse_args()
    tools = None
    if a.tools_json:
        with open(a.tools_json, encoding="utf-8") as fh:
            tools = json.load(fh)
        tools = tools.get("result", tools).get("tools", tools) if isinstance(tools, dict) else tools
    be = Backend(a.lang, a.doc, a.out_dir, url=a.url, log_path=a.log, tools=tools, api_dir=a.api_dir, timeout=a.timeout)
    serve_stdio("pivxel-codemode-" + a.lang, be.tool_defs, be.call)


if __name__ == "__main__":
    main()
