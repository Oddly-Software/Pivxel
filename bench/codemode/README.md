# Code Mode benchmark for Pivxel

Compares three ways for an LLM to draw a 32x32 "Claude sparkle logo" in Pivxel:

- `mcp`: the 68 Pivxel tools called directly (the `doc` argument is hidden and forced by the host)
- `py`: one `run_python` tool; the model writes Python against a generated API module
- `ts`: one `run_typescript` tool; the model writes TypeScript (Deno) against a generated API module

Metrics per run: input/output tokens, wall time, turns, tool calls (model-facing), tool errors, Pivxel calls,
cost (Claude only), and a success score on the exported PNG.

Python 3 standard library only (PIL is used only for the contact sheet, and skipped if missing).
Needs: Pivxel running with MCP on http://127.0.0.1:3847/mcp, `bwrap` (/usr/bin/bwrap), Deno (~/.deno/bin/deno),
and for Claude runs the Claude Code CLI (~/.local/bin/claude).

## Run

    cd bench/codemode
    python3 run_bench.py --models claude-haiku --modes mcp,py,ts --repeats 3 --parallel 3
    python3 run_bench.py --models claude-haiku,claude-sonnet --repeats 5 --parallel 4

Local model (OpenAI-compatible server on http://127.0.0.1:8000/v1, local runs are sequential):

    ./oddly.sh gemma12                       # in another terminal
    python3 run_bench.py --models local:gemma12 --repeats 5
    python3 run_bench.py --models local:gemma12 --local-url http://127.0.0.1:8000/v1 --local-model Arc-Engine

Claude runs cost subscription usage; try `--repeats 1 --modes py` first. `--minimal-system-prompt`
replaces Claude Code's default system prompt with a one-liner (removes most fixed overhead).

Output goes to `results/<timestamp>/`: `results.jsonl` (one line per run), `summary.md`,
`contact-sheet.png`, `api/` (generated API modules and summaries), and one folder per run with
`art.png`, `art.pivxel`, `calls.jsonl` (tool call log), `prompt.txt`, and the raw Claude output or the
local transcript.

## Files

- `gen_api.py` generates `pivxel_api.py`, `pivxel_api.ts` and compact API summaries from tools/list
  (`python3 gen_api.py --out generated`)
- `sandbox.py` `run_code(lang, code, doc_name, timeout=60)` returns `{stdout, error, calls, duration}`
- `backend.py` tool backend shared by the MCP servers and the local driver
- `codemode_mcp.py` stdio MCP server with one tool (`--lang py|ts --doc NAME --out-dir DIR`)
- `mcp_doc_proxy.py` stdio MCP server forwarding all Pivxel tools with doc forced (`--doc NAME --out-dir DIR`)
- `driver_claude.py`, `driver_local.py` the two drivers; `task.py` + `prompt.txt` the shared task prompt
- `score.py` success checks on art.png (`python3 score.py results/<ts>/<run>`)
- `run_bench.py` the orchestrator

## Isolation

- Python code: bubblewrap, `--unshare-all` (no network), read-only /usr and /lib*, tmpfs /tmp, no /home,
  `--die-with-parent --new-session`, `python3 -I`. RPC rides on the real stdin/stdout (dup'ed), `print()`
  goes to a buffer returned at the end.
- TypeScript code: `deno run --no-prompt --no-config --no-remote` with no `--allow-*` flags; `console.log`
  is captured. Deno itself is the only barrier (no bwrap around it).
- Host: forces `doc`, rewrites relative `path`/`*_path` arguments into the run's output dir and rejects
  paths outside it, caps 500 Pivxel calls per run, enforces the timeout (default 60s per code run).
- Claude Code: `--strict-mcp-config`, `--tools ""`, `--disallowedTools` list, `--setting-sources ""`,
  `--disable-slash-commands`, `--no-session-persistence`, empty temp cwd, auto-memory disabled by env.
  Claude Code's own system prompt and tool-use machinery are not removable and count in every run's tokens.

## Scoring

`art.png` is a sanity gate, not a quality judgment. It must exist, be 32x32 (or a multiple of 32, downsampled),
have between 60 and 55% of the canvas (563 of 1024) opaque pixels, have the four 3x3 corner regions fully
transparent, have at least 60% of opaque pixels near the palette (RGB distance <= 70 from
#D97757/#B85C3E/#E8957A or orange hue), a centroid within 3 px of the canvas centre, and a radial symmetry >= 0.40
(best overlap of the shape with itself rotated by 360/n degrees, n = 8..12; a weak gate that rejects noise and
lines). Judge real quality on the contact sheet by eye. `art.pivxel` must also exist. Thresholds are constants at
the top of `score.py`.

## Tests

    python3 -m unittest discover -s tests -t .

`tests/test_live.py` talks to the running Pivxel and is skipped when it is not reachable.
