#!/usr/bin/env python3
"""Run one benchmark task through Claude Code (claude -p) with an isolated MCP server.

Isolation: --strict-mcp-config with only our server, --tools "" (no built-ins) plus an explicit
--disallowedTools list, --setting-sources "" (no user/project/local settings, hooks or plugins
enabled via settings), --disable-slash-commands, --no-session-persistence, a fresh empty cwd,
auto-memory disabled by env. Not isolated: Claude Code's own system prompt and tool-use
machinery (their tokens are counted in every run).
"""
import json
import os
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import DEFAULT_URL, HERE  # noqa: E402
from task import build_prompt  # noqa: E402

CLAUDE = os.path.expanduser("~/.local/bin/claude")
MODELS = {"claude-haiku": "haiku", "claude-sonnet": "sonnet"}
BUILTINS = ["Bash", "Edit", "Write", "Read", "Glob", "Grep", "WebFetch", "WebSearch", "Task", "Agent",
            "TodoWrite", "NotebookEdit", "Skill"]


def read_log(path):
    entries = []
    if os.path.exists(path):
        with open(path, encoding="utf-8") as fh:
            for ln in fh:
                try:
                    entries.append(json.loads(ln))
                except ValueError:
                    pass
    return entries


def build_command(model, prompt, mcp_config_path, max_turns=40, minimal_system_prompt=False):
    cmd = [CLAUDE, "-p", prompt, "--model", MODELS.get(model, model), "--output-format", "json",
           "--strict-mcp-config", "--mcp-config", mcp_config_path,
           "--allowedTools", "mcp__bench__*",
           "--tools", "",
           "--disallowedTools", *BUILTINS,
           "--setting-sources", "",
           "--disable-slash-commands", "--no-session-persistence",
           "--exclude-dynamic-system-prompt-sections",
           "--max-turns", str(max_turns)]
    if minimal_system_prompt:
        cmd += ["--system-prompt", "You are a helpful assistant that completes tasks using the provided tools."]
    return cmd


def mcp_config(mode, doc, out_dir, log_path, api_dir, url):
    if mode == "mcp":
        args = [os.path.join(HERE, "mcp_doc_proxy.py"), "--doc", doc, "--out-dir", out_dir, "--log", log_path,
                "--url", url]
    else:
        args = [os.path.join(HERE, "codemode_mcp.py"), "--lang", mode, "--doc", doc, "--out-dir", out_dir,
                "--log", log_path, "--url", url]
        if api_dir:
            args += ["--api-dir", api_dir]
    return {"mcpServers": {"bench": {"command": sys.executable, "args": args}}}


def parse_output(text):
    """claude --output-format json -> the result object (dict or last 'result' event of a list)."""
    data = json.loads(text)
    if isinstance(data, list):
        data = next((e for e in reversed(data) if isinstance(e, dict) and e.get("type") == "result"), {})
    return data


def metrics_from_result(res, entries):
    u = res.get("usage") or {}
    inp = int(u.get("input_tokens") or 0)
    cc = int(u.get("cache_creation_input_tokens") or 0)
    cr = int(u.get("cache_read_input_tokens") or 0)
    calls = [e for e in entries if e.get("type") == "tool_call"]
    pcalls = [e for e in entries if e.get("type") == "pivxel_call"]
    return {
        "input_tokens": inp, "cache_creation_tokens": cc, "cache_read_tokens": cr,
        "input_total": inp + cc + cr, "output_tokens": int(u.get("output_tokens") or 0),
        "cost_usd": res.get("total_cost_usd"), "api_duration_ms": res.get("duration_api_ms"),
        "claude_duration_ms": res.get("duration_ms"), "turns": res.get("num_turns"),
        "is_error": bool(res.get("is_error")), "subtype": res.get("subtype"),
        "tool_calls": len(calls), "tool_errors": sum(1 for e in calls if not e.get("ok")),
        "pivxel_calls": len(pcalls), "pivxel_errors": sum(1 for e in pcalls if not e.get("ok")),
        "final_text": (res.get("result") or "")[:500],
    }


def run_claude(model, mode, run_dir, doc, api_dir=None, url=DEFAULT_URL, max_turns=40, timeout=900,
               minimal_system_prompt=False):
    """Run the task. The canvas for `doc` must already exist. Returns a metrics dict."""
    os.makedirs(run_dir, exist_ok=True)
    out_dir = os.path.abspath(run_dir)
    log_path = os.path.join(out_dir, "calls.jsonl")
    cfg_path = os.path.join(out_dir, "mcp.json")
    with open(cfg_path, "w", encoding="utf-8") as fh:
        json.dump(mcp_config(mode, doc, out_dir, log_path, api_dir, url), fh, indent=1)
    prompt = build_prompt(mode, out_dir)
    with open(os.path.join(out_dir, "prompt.txt"), "w", encoding="utf-8") as fh:
        fh.write(prompt)
    cmd = build_command(model, prompt, cfg_path, max_turns, minimal_system_prompt)
    env = dict(os.environ, CLAUDE_CODE_DISABLE_AUTO_MEMORY="1", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
    cwd = tempfile.mkdtemp(prefix="bench-cwd-")
    t0 = time.time()
    try:
        proc = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
        stdout, stderr, rc = proc.stdout, proc.stderr, proc.returncode
    except subprocess.TimeoutExpired as exc:
        stdout, stderr, rc = (exc.stdout or ""), "timeout after %ss" % timeout, -1
        if isinstance(stdout, bytes):
            stdout = stdout.decode("utf-8", "replace")
    wall = time.time() - t0
    with open(os.path.join(out_dir, "claude_output.json"), "w", encoding="utf-8") as fh:
        fh.write(stdout)
    entries = read_log(log_path)
    try:
        res = parse_output(stdout)
        m = metrics_from_result(res, entries)
    except ValueError:
        res = {}
        m = metrics_from_result({"is_error": True}, entries)
    m.update({"wall_s": round(wall, 2), "returncode": rc, "driver": "claude"})
    if rc != 0 or m["is_error"]:
        m["error"] = (stderr or m.get("final_text") or "claude failed")[:500]
    try:
        os.rmdir(cwd)
    except OSError:
        pass
    return m


if __name__ == "__main__":
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default="claude-haiku")
    ap.add_argument("--mode", default="py", choices=["mcp", "py", "ts"])
    ap.add_argument("--run-dir", required=True)
    ap.add_argument("--doc", default="bench-manual")
    ap.add_argument("--url", default=DEFAULT_URL)
    a = ap.parse_args()
    print(json.dumps(run_claude(a.model, a.mode, a.run_dir, a.doc, url=a.url), indent=1))
