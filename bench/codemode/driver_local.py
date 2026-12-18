#!/usr/bin/env python3
"""Chat loop against an OpenAI-compatible server (chat/completions with tools)."""
import json
import os
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from backend import Backend  # noqa: E402
from common import DEFAULT_URL, result_text  # noqa: E402
from task import build_prompt  # noqa: E402

SYSTEM = "You are a helpful assistant that completes tasks by calling the provided tools."


def to_openai_tools(tool_defs):
    return [{"type": "function", "function": {"name": t["name"], "description": t.get("description", ""),
                                              "parameters": t.get("inputSchema") or {"type": "object", "properties": {}}}}
            for t in tool_defs]


def chat(base_url, payload, timeout=900):
    req = urllib.request.Request(base_url.rstrip("/") + "/chat/completions", data=json.dumps(payload).encode(),
                                 headers={"Content-Type": "application/json", "Authorization": "Bearer none"})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def tool_result_text(res):
    text = result_text(res)
    n_img = sum(1 for c in res.get("content", []) if c.get("type") == "image")
    if n_img:
        text += "\n[%d image(s) omitted]" % n_img
    return text


def run_local(base_url, model_name, mode, run_dir, doc, api_dir=None, url=DEFAULT_URL, max_turns=40,
              temperature=0.2, backend=None, chat_fn=None, request_timeout=900):
    """The canvas for `doc` must already exist. Returns a metrics dict."""
    os.makedirs(run_dir, exist_ok=True)
    out_dir = os.path.abspath(run_dir)
    log_path = os.path.join(out_dir, "calls.jsonl")
    be = backend or Backend(mode, doc, out_dir, url=url, log_path=log_path, api_dir=api_dir)
    chat_fn = chat_fn or (lambda p: chat(base_url, p, request_timeout))
    tools = to_openai_tools(be.tool_defs())
    prompt = build_prompt(mode, out_dir)
    messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": prompt}]
    prompt_tokens = completion_tokens = turns = 0
    error = None
    final = ""
    t0 = time.time()
    for _ in range(max_turns):
        payload = {"model": model_name, "messages": messages, "tools": tools, "temperature": temperature}
        try:
            resp = chat_fn(payload)
        except Exception as exc:
            error = "chat request failed: %s" % exc
            break
        turns += 1
        usage = resp.get("usage") or {}
        prompt_tokens += int(usage.get("prompt_tokens") or 0)
        completion_tokens += int(usage.get("completion_tokens") or 0)
        msg = (resp.get("choices") or [{}])[0].get("message") or {}
        calls = msg.get("tool_calls") or []
        final = msg.get("content") or final
        amsg = {"role": "assistant", "content": msg.get("content") or ""}
        if calls:
            amsg["tool_calls"] = calls
        messages.append(amsg)
        if not calls:
            break
        for tc in calls:
            fn = tc.get("function") or {}
            try:
                args = json.loads(fn.get("arguments") or "{}")
                if not isinstance(args, dict):
                    raise ValueError("arguments must be a JSON object")
                res = be.call(fn.get("name"), args)
                text = tool_result_text(res)
            except ValueError as exc:
                be.tool_calls += 1
                be.tool_errors += 1
                be.log.write({"type": "tool_call", "tool": fn.get("name"), "ok": False})
                text = "Invalid tool arguments: %s" % exc
            messages.append({"role": "tool", "tool_call_id": tc.get("id") or "call_%d" % len(messages),
                             "content": text[:20000]})
    else:
        error = "max turns (%d) reached" % max_turns
    wall = time.time() - t0
    with open(os.path.join(out_dir, "transcript.json"), "w", encoding="utf-8") as fh:
        json.dump(messages, fh, indent=1)
    pivxel_calls = be.proxy.calls
    m = {"driver": "local", "input_tokens": prompt_tokens, "input_total": prompt_tokens,
         "cache_creation_tokens": 0, "cache_read_tokens": 0, "output_tokens": completion_tokens,
         "cost_usd": None, "turns": turns, "tool_calls": be.tool_calls, "tool_errors": be.tool_errors,
         "pivxel_calls": pivxel_calls, "pivxel_errors": be.proxy.errors, "wall_s": round(wall, 2),
         "is_error": error is not None, "final_text": final[:500]}
    if error:
        m["error"] = error
    return m
