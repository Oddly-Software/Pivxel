# Code Mode vs MCP tools: first results (2026-12-18)

Task: draw the Claude sparkle logo on a 32x32 canvas in Pivxel, then save and export.
Five runs per model and mode. Modes: `mcp` (the 68 Pivxel tools directly), `py` (one
`run_python` tool with a generated Pivxel API), `ts` (one `run_typescript` tool, Deno).
Claude ran through the Claude Code CLI on a subscription; local models ran through
`oddly.sh` (llama.cpp, Arc B580). Result folders: `results/20261218-161354` (Claude),
`results/20261218-161505` (Mellum), `results/20261218-162100` (Gemma), combined sheet
`report/combined-contact-sheet.png`.

| Model | Mode | Pass | Input tokens (median) | Output tokens (median) | Wall s (median) | Cost per run |
|---|---|---|---|---|---|---|
| Claude Haiku | mcp | 4/5 | 150,905 | 17,890 | 83.9 | $0.015 |
| Claude Haiku | py | 5/5 | 13,037 | 2,692 | 15.8 | $0.002 |
| Claude Haiku | ts | 5/5 | 12,632 | 2,380 | 14.1 | $0.002 |
| Claude Sonnet | mcp | 5/5 | 91,473 | 4,289 | 33.1 | $0.099 |
| Claude Sonnet | py | 5/5 | 15,060 | 1,330 | 9.7 | $0.024 |
| Claude Sonnet | ts | 5/5 | 9,718 | 1,175 | 10.9 | $0.023 |
| Mellum 12B (local) | mcp | 0/5 | 199,288 | 842 | 14.3 | free |
| Mellum 12B (local) | py | 5/5 | 24,178 | 2,429 | 31.3 | free |
| Mellum 12B (local) | ts | 5/5 | 8,623 | 917 | 12.0 | free |
| Gemma 4 12B (local) | mcp | 0/5 | 9,762 | 55,773 | 672.6 | free |
| Gemma 4 12B (local) | py | 4/5 | 15,318 | 11,114 | 128.3 | free |
| Gemma 4 12B (local) | ts | 2/5 | 8,154 | 4,000 | 52.3 | free |

Cost is the Claude Code CLI's own estimate per run (subscription, not billed). Claude
input tokens include Claude Code's system prompt and cache reads in every mode.

## Findings

- Cheaper: Code Mode used 6 to 23 times fewer input tokens than the 68 MCP tools for
  every model, and Claude's estimated cost fell 4 to 7 times.
- Faster: 3 to 6 times faster for Claude; for local models the gain came from not failing.
- Better: equal for Sonnet; slightly better for Haiku; decisive for the local models.
  Mellum filled the whole canvas in every MCP run; Gemma looped until its 65,536-token
  context was full and never called a tool. With one code tool both drew sparkles.
- Quality by eye: Sonnet's code-mode stars are the cleanest (trig-drawn 10 to 12 rays);
  Haiku's are good; Mellum's are thin but correct; Gemma's are mixed (blocky, two overfilled).
- Python vs TypeScript: no clear winner. Claude was equal in both. Mellum was equal and
  cheaper in TypeScript. Gemma passed more often in Python (4/5 vs 2/5).
- Simpler: no. Code Mode needs an API generator, a sandbox (bubblewrap, Deno) and an RPC
  proxy; about 1,600 lines here. MCP stays underneath; Code Mode is a layer on top.

## Limits of this test

- One task, five runs each, one drawing style; numbers are indicative, not statistics.
- The automatic score is a sanity check (transparent background, not overfilled, centred,
  orange, roughly radial); quality was judged by eye from the contact sheets.
- MCP mode lets Claude see `preview` images; code modes do not. That favours MCP mode.
- Claude Code's own system prompt is in every Claude run and could not be removed on a
  subscription (`--bare` needs an API key).
- Not tested yet: OpenAI, DeepSeek, Anthropic's built-in programmatic tool calling, and
  tasks with many steps (animation, layers).
