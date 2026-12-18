#!/usr/bin/env python3
"""Benchmark runner: models x modes x repeats -> results.jsonl, summary.md, contact-sheet.png."""
import argparse
import concurrent.futures as cf
import json
import os
import statistics
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen_api  # noqa: E402
from common import DEFAULT_URL, HERE, fetch_tools, http_call_tool  # noqa: E402
from score import score_run  # noqa: E402

MODES = ("mcp", "py", "ts")


def make_jobs(models, modes, repeats):
    return [{"model": m, "mode": mode, "rep": r} for r in range(1, repeats + 1) for m in models for mode in modes]


def run_one(job, results_dir, api_dir, url, args):
    model, mode, rep = job["model"], job["mode"], job["rep"]
    run_id = "%s_%s_%d" % (model.replace(":", "-"), mode, rep)
    run_dir = os.path.join(results_dir, run_id)
    os.makedirs(run_dir, exist_ok=True)
    doc = "bench-%s-%s" % (os.path.basename(results_dir), run_id)
    row = {"run_id": run_id, "model": model, "mode": mode, "rep": rep, "doc": doc}
    res = http_call_tool(url, "create_canvas", {"width": 32, "height": 32, "doc": doc})
    if res.get("isError"):
        row.update({"success": False, "is_error": True, "error": "create_canvas failed: %s" % res["content"][0].get("text")})
        return row
    try:
        if model.startswith("local:"):
            from driver_local import run_local
            m = run_local(args.local_url, args.local_model, mode, run_dir, doc, api_dir=api_dir, url=url,
                          max_turns=args.max_turns)
        else:
            from driver_claude import run_claude
            m = run_claude(model, mode, run_dir, doc, api_dir=api_dir, url=url, max_turns=args.max_turns,
                           timeout=args.timeout, minimal_system_prompt=args.minimal_system_prompt)
    except Exception as exc:
        m = {"is_error": True, "error": "driver crashed: %r" % exc}
    finally:
        http_call_tool(url, "close_document", {"doc": doc})
    sc = score_run(run_dir)
    row.update(m)
    row.update({"success": sc["success"], "score": sc})
    return row


def _stat(vals, f):
    vals = [v for v in vals if v is not None]
    return f(vals) if vals else None


def fmt(v, nd=0):
    return "-" if v is None else ("%.*f" % (nd, v))


def summarize(rows):
    groups = {}
    for r in rows:
        groups.setdefault((r["model"], r["mode"]), []).append(r)
    out = ["| model | mode | runs | success | input med | input mean | output med | output mean | wall s med | "
           "turns med | tool calls med | tool errors mean | pivxel calls med |",
           "|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for (model, mode), rs in sorted(groups.items()):
        def col(k):
            return [r.get(k) for r in rs]
        med, mean = statistics.median, statistics.mean
        ok = sum(1 for r in rs if r.get("success"))
        out.append("| %s | %s | %d | %d/%d (%.0f%%) | %s | %s | %s | %s | %s | %s | %s | %s | %s |" % (
            model, mode, len(rs), ok, len(rs), 100.0 * ok / len(rs),
            fmt(_stat(col("input_total"), med)), fmt(_stat(col("input_total"), mean)),
            fmt(_stat(col("output_tokens"), med)), fmt(_stat(col("output_tokens"), mean)),
            fmt(_stat(col("wall_s"), med), 1), fmt(_stat(col("turns"), med), 1),
            fmt(_stat(col("tool_calls"), med), 1), fmt(_stat(col("tool_errors"), mean), 2),
            fmt(_stat(col("pivxel_calls"), med), 1)))
    out.append("")
    out.append("Input tokens include cache creation and cache reads for Claude runs. Cost (USD, Claude only):")
    for (model, mode), rs in sorted(groups.items()):
        costs = [r.get("cost_usd") for r in rs if r.get("cost_usd") is not None]
        if costs:
            out.append("- %s / %s: total %.4f, mean %.4f" % (model, mode, sum(costs), statistics.mean(costs)))
    return "\n".join(out) + "\n"


def contact_sheet(rows, results_dir, cell=160):
    try:
        from PIL import Image, ImageDraw
    except ImportError:
        return None
    cols = min(6, max(1, len(rows)))
    nrows = (len(rows) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * cell, nrows * (cell + 30)), (40, 40, 48))
    d = ImageDraw.Draw(sheet)
    for i, r in enumerate(rows):
        x0, y0 = (i % cols) * cell, (i // cols) * (cell + 30)
        png = os.path.join(results_dir, r["run_id"], "art.png")
        d.rectangle([x0 + 4, y0 + 4, x0 + cell - 4, y0 + cell - 4], fill=(70, 70, 80))
        if os.path.exists(png):
            try:
                im = Image.open(png).convert("RGBA")
                im = im.resize((cell - 16, cell - 16), Image.NEAREST)
                sheet.paste(im, (x0 + 8, y0 + 8), im)
            except Exception:
                pass
        d.text((x0 + 6, y0 + cell), "#%d %s" % (i + 1, "PASS" if r.get("success") else "FAIL"), fill=(255, 255, 255))
        d.text((x0 + 6, y0 + cell + 12), "%s %s r%d" % (r["model"], r["mode"], r["rep"]), fill=(200, 200, 210))
    path = os.path.join(results_dir, "contact-sheet.png")
    sheet.save(path)
    return path


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--models", required=True, help="comma list: claude-haiku, claude-sonnet, local:<label>")
    ap.add_argument("--modes", default="mcp,py,ts")
    ap.add_argument("--repeats", type=int, default=1)
    ap.add_argument("--parallel", type=int, default=1, help="concurrent Claude runs (local runs are sequential)")
    ap.add_argument("--url", default=DEFAULT_URL)
    ap.add_argument("--local-url", default="http://127.0.0.1:8000/v1")
    ap.add_argument("--local-model", default="Arc-Engine")
    ap.add_argument("--max-turns", type=int, default=40)
    ap.add_argument("--timeout", type=int, default=900, help="per Claude run, seconds")
    ap.add_argument("--minimal-system-prompt", action="store_true",
                    help="replace Claude Code's default system prompt with a one-liner")
    ap.add_argument("--results-root", default=os.path.join(HERE, "results"))
    args = ap.parse_args()

    models = [m.strip() for m in args.models.split(",") if m.strip()]
    modes = [m.strip() for m in args.modes.split(",") if m.strip()]
    for m in modes:
        if m not in MODES:
            ap.error("unknown mode %s" % m)
    results_dir = os.path.join(args.results_root, time.strftime("%Y%m%d-%H%M%S"))
    os.makedirs(results_dir, exist_ok=True)
    api_dir = os.path.join(results_dir, "api")
    gen_api.write_all(api_dir, fetch_tools(args.url))
    jobs = make_jobs(models, modes, args.repeats)
    claude_jobs = [j for j in jobs if not j["model"].startswith("local:")]
    local_jobs = [j for j in jobs if j["model"].startswith("local:")]
    rows = []
    jsonl = open(os.path.join(results_dir, "results.jsonl"), "a", encoding="utf-8")

    def record(row):
        rows.append(row)
        jsonl.write(json.dumps(row) + "\n")
        jsonl.flush()
        print("[%d/%d] %s success=%s in=%s out=%s wall=%ss turns=%s calls=%s" % (
            len(rows), len(jobs), row["run_id"], row.get("success"), row.get("input_total"),
            row.get("output_tokens"), row.get("wall_s"), row.get("turns"), row.get("tool_calls")), flush=True)

    if claude_jobs:
        with cf.ThreadPoolExecutor(max_workers=max(1, args.parallel)) as ex:
            futs = [ex.submit(run_one, j, results_dir, api_dir, args.url, args) for j in claude_jobs]
            for f in cf.as_completed(futs):
                record(f.result())
    for j in local_jobs:
        record(run_one(j, results_dir, api_dir, args.url, args))
    jsonl.close()
    rows.sort(key=lambda r: (r["model"], r["mode"], r["rep"]))
    with open(os.path.join(results_dir, "summary.md"), "w", encoding="utf-8") as fh:
        fh.write("# Code Mode benchmark\n\n" + summarize(rows))
    sheet = contact_sheet(rows, results_dir)
    print("results: %s%s" % (results_dir, "" if sheet else " (no contact sheet: PIL missing)"))


if __name__ == "__main__":
    main()
