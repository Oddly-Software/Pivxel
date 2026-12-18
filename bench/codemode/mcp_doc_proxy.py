#!/usr/bin/env python3
"""stdio MCP server forwarding to Pivxel HTTP with doc forced and paths confined.

The model sees the Pivxel tools without the "doc" parameter.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from backend import Backend  # noqa: E402
from common import DEFAULT_URL, serve_stdio  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--doc", required=True)
    ap.add_argument("--out-dir", required=True)
    ap.add_argument("--log", help="JSONL call log")
    ap.add_argument("--url", default=DEFAULT_URL)
    ap.add_argument("--tools-json", help="use this tools/list JSON instead of fetching from Pivxel (tests)")
    a = ap.parse_args()
    tools = None
    if a.tools_json:
        with open(a.tools_json, encoding="utf-8") as fh:
            tools = json.load(fh)
        tools = tools.get("result", tools).get("tools", tools) if isinstance(tools, dict) else tools
    be = Backend("mcp", a.doc, a.out_dir, url=a.url, log_path=a.log, tools=tools)
    serve_stdio("pivxel-doc-proxy", be.tool_defs, be.call)


if __name__ == "__main__":
    main()
