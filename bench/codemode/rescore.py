#!/usr/bin/env python3
"""Re-score every run in a results dir: rewrite results.jsonl score/success, summary.md, contact-sheet.png."""
import json
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from run_bench import contact_sheet, summarize  # noqa: E402
from score import score_run  # noqa: E402


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: rescore.py <results_dir>")
    d = os.path.abspath(sys.argv[1])
    path = os.path.join(d, "results.jsonl")
    shutil.copyfile(path, path + ".bak")
    with open(path, encoding="utf-8") as fh:
        rows = [json.loads(line) for line in fh if line.strip()]
    for r in rows:
        sc = score_run(os.path.join(d, r["run_id"]))
        r["score"], r["success"] = sc, sc["success"]
    with open(path, "w", encoding="utf-8") as fh:
        for r in rows:
            fh.write(json.dumps(r) + "\n")
    rows.sort(key=lambda r: (r["model"], r["mode"], r["rep"]))
    with open(os.path.join(d, "summary.md"), "w", encoding="utf-8") as fh:
        fh.write("# Code Mode benchmark\n\n" + summarize(rows))
    contact_sheet(rows, d)
    for r in rows:
        s = r["score"]
        print("%-22s %s radial=%.3f n=%s mirror=%.3f %s" % (
            r["run_id"], "PASS" if r["success"] else "FAIL", s["radial_symmetry"], s["best_n"], s["symmetry"], s["reason"]))
    print()
    print(open(os.path.join(d, "summary.md"), encoding="utf-8").read())


if __name__ == "__main__":
    main()
