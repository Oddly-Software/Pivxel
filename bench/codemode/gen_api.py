"""Generate pivxel_api.py, pivxel_api.ts and compact API summaries from Pivxel's tools/list.

The generated modules do no networking. Each call is written as one JSON line
{"call": name, "args": {...}} on the RPC channel (real stdin/stdout) and one JSON
line {"ok": bool, "result": ..., "error": ...} is read back. The "doc" parameter is
omitted; the host injects it.
"""
import argparse
import json
import keyword
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import DEFAULT_URL, fetch_tools  # noqa: E402

HIDDEN_PARAMS = {"doc"}


# ---------------------------------------------------------------- helpers
def camel(name):
    parts = name.split("_")
    return parts[0] + "".join(p[:1].upper() + p[1:] for p in parts[1:])


def pascal(name):
    return "".join(p[:1].upper() + p[1:] for p in name.split("_"))


def py_ident(name):
    name = re.sub(r"\W", "_", name)
    if not name or name[0].isdigit():
        name = "_" + name
    return name + "_" if keyword.iskeyword(name) else name


def visible_props(tool):
    schema = tool.get("inputSchema") or {}
    props = schema.get("properties") or {}
    required = [r for r in (schema.get("required") or []) if r not in HIDDEN_PARAMS]
    req = [(k, props[k]) for k in required if k in props]
    opt = [(k, v) for k, v in props.items() if k not in HIDDEN_PARAMS and k not in required]
    return req, opt


def first_sentence(text, limit=140):
    text = " ".join((text or "").split())
    m = re.search(r"(?<=[.!?])\s", text)
    if m:
        text = text[: m.start()]
    return text if len(text) <= limit else text[: limit - 3] + "..."


def schema_types(schema):
    t = schema.get("type")
    if isinstance(t, list):
        return [x for x in t if x != "null"], "null" in t
    return ([t] if t else []), False


def param_note(schema):
    bits = []
    if "default" in schema:
        bits.append("default %s" % json.dumps(schema["default"]))
    if "minimum" in schema or "maximum" in schema:
        bits.append("range %s..%s" % (schema.get("minimum", ""), schema.get("maximum", "")))
    if schema.get("enum"):
        bits.append("one of %s" % ", ".join(json.dumps(e) for e in schema["enum"]))
    return bits


# ---------------------------------------------------------------- python types
PY_SCALAR = {"string": "str", "integer": "int", "number": "float", "boolean": "bool"}


def py_type(s, compact=False):
    if not isinstance(s, dict) or not s:
        return "Any"
    for key in ("anyOf", "oneOf"):
        if s.get(key):
            return " | ".join(py_type(x, compact) for x in s[key])
    if s.get("enum"):
        vals = s["enum"]
        if compact:
            return "|".join(json.dumps(v) for v in vals)
        return "Literal[%s]" % ", ".join(json.dumps(v) for v in vals)
    types, _ = schema_types(s)
    if not types:
        return "Any"
    out = []
    for t in types:
        if t in PY_SCALAR:
            out.append(PY_SCALAR[t])
        elif t == "array":
            items = s.get("items")
            out.append("list[%s]" % py_type(items, compact) if items else "list")
        elif t == "object":
            props = s.get("properties")
            if compact and props:
                req = set(s.get("required") or [])
                out.append("{%s}" % ", ".join(
                    "%s%s: %s" % (k, "" if k in req else "?", py_type(v, True)) for k, v in props.items()))
            else:
                out.append("dict[str, Any]" if not compact else "dict")
        else:
            out.append("Any")
    return " | ".join(out)


# ---------------------------------------------------------------- ts types
TS_SCALAR = {"string": "string", "integer": "number", "number": "number", "boolean": "boolean"}


def ts_type(s):
    if not isinstance(s, dict) or not s:
        return "unknown"
    for key in ("anyOf", "oneOf"):
        if s.get(key):
            return " | ".join(ts_type(x) for x in s[key])
    if s.get("enum"):
        return " | ".join(json.dumps(v) for v in s["enum"])
    types, _ = schema_types(s)
    if not types:
        return "unknown"
    out = []
    for t in types:
        if t in TS_SCALAR:
            out.append(TS_SCALAR[t])
        elif t == "array":
            items = s.get("items")
            inner = ts_type(items) if items else "unknown"
            out.append("(%s)[]" % inner if (" | " in inner) else "%s[]" % inner)
        elif t == "object":
            props = s.get("properties")
            if props:
                req = set(s.get("required") or [])
                out.append("{ %s }" % "; ".join(
                    "%s%s: %s" % (json.dumps(k) if not k.isidentifier() else k, "" if k in req else "?", ts_type(v))
                    for k, v in props.items()))
            else:
                out.append("Record<string, unknown>")
        else:
            out.append("unknown")
    return " | ".join(out)


def ts_key(k):
    return k if k.isidentifier() else json.dumps(k)


# ---------------------------------------------------------------- python module
PY_HEADER = '''"""Pivxel API for sandboxed code (generated by gen_api.py; do not edit).

Every function returns the parsed JSON result of the tool and raises PivxelError
when the tool reports an error. No network: calls go to the host over stdin/stdout.
"""
import json
import os
from typing import Any, Literal, Optional

__all__ = ["PivxelError", %(names)s]


class PivxelError(Exception):
    """Raised when a Pivxel tool call fails."""


_chan = None


def _open_channel():
    """Duplicate the real stdin/stdout as the RPC channel (user prints go elsewhere)."""
    global _chan
    if _chan is None:
        _chan = (os.fdopen(os.dup(0), "r", encoding="utf-8"),
                 os.fdopen(os.dup(1), "w", encoding="utf-8"))
    return _chan


def _send(obj):
    _, out = _open_channel()
    out.write(json.dumps(obj) + "\\n")
    out.flush()


def _call(name, args):
    inp, _ = _open_channel()
    _send({"call": name, "args": {k: v for k, v in args.items() if v is not None}})
    line = inp.readline()
    if not line:
        raise PivxelError("host closed the RPC channel")
    reply = json.loads(line)
    if not reply.get("ok"):
        raise PivxelError(reply.get("error", "unknown error"))
    return reply.get("result")

'''


def py_function(tool):
    req, opt = visible_props(tool)
    names = {}
    for k, _ in req + opt:
        names[k] = py_ident(k)
    params = ["%s: %s" % (names[k], py_type(v)) for k, v in req]
    if opt:
        params.append("*")
        params += ["%s: Optional[%s] = None" % (names[k], py_type(v)) for k, v in opt]
    fname = py_ident(tool["name"])
    doc = (tool.get("description") or "").replace("\\", "\\\\").replace('"""', "'''")
    lines = ["def %s(%s) -> Any:" % (fname, ", ".join(params)), '    """%s' % doc]
    allp = req + opt
    if allp:
        lines += ["", "    Args:"]
        for k, v in allp:
            desc = " ".join((v.get("description") or "").split()).replace("\\", "\\\\").replace('"""', "'''")
            note = param_note(v)
            lines.append("        %s: %s%s" % (names[k], desc, (" (%s)" % "; ".join(note)) if note else ""))
    lines.append('    """')
    items = ", ".join("%s: %s" % (json.dumps(k), names[k]) for k, _ in allp)
    lines.append("    return _call(%s, {%s})" % (json.dumps(tool["name"]), items))
    return fname, "\n".join(lines)


def gen_python(tools):
    funcs = [py_function(t) for t in tools]
    head = PY_HEADER % {"names": ", ".join(json.dumps(n) for n, _ in funcs)}
    return head + "\n\n" + "\n\n\n".join(src for _, src in funcs) + "\n"


# ---------------------------------------------------------------- typescript module
TS_HEADER = '''// Pivxel API for sandboxed code (generated by gen_api.py; do not edit).
// Every function resolves to the parsed JSON result of the tool and rejects with
// PivxelError when the tool reports an error. No network: calls go to the host
// over stdin/stdout.

export class PivxelError extends Error {}

const _enc = new TextEncoder();
const _dec = new TextDecoder();
let _buf = "";
let _chain: Promise<unknown> = Promise.resolve();

async function _readLine(): Promise<string | null> {
  const chunk = new Uint8Array(65536);
  while (true) {
    const i = _buf.indexOf("\\n");
    if (i >= 0) {
      const line = _buf.slice(0, i);
      _buf = _buf.slice(i + 1);
      return line;
    }
    const n = await Deno.stdin.read(chunk);
    if (n === null) return null;
    _buf += _dec.decode(chunk.subarray(0, n), { stream: true });
  }
}

export async function _send(obj: unknown): Promise<void> {
  let b = _enc.encode(JSON.stringify(obj) + "\\n");
  while (b.length) {
    const n = await Deno.stdout.write(b);
    b = b.subarray(n);
  }
}

function _call(name: string, args: object): Promise<any> {
  const clean: Record<string, unknown> = {};
  for (const [k, v] of Object.entries((args ?? {}) as Record<string, unknown>)) if (v !== undefined && v !== null) clean[k] = v;
  const run = async () => {
    await _send({ call: name, args: clean });
    const line = await _readLine();
    if (line === null) throw new PivxelError("host closed the RPC channel");
    const reply = JSON.parse(line);
    if (!reply.ok) throw new PivxelError(reply.error ?? "unknown error");
    return reply.result;
  };
  const p = _chain.then(run, run);
  _chain = p.catch(() => {});
  return p;
}
'''


def ts_function(tool):
    req, opt = visible_props(tool)
    fname = camel(tool["name"])
    iface = pascal(tool["name"]) + "Args"
    lines = ["/** Arguments for %s. */" % fname, "export interface %s {" % iface]
    for k, v in req + opt:
        desc = " ".join((v.get("description") or "").split()).replace("*/", "* /")
        note = param_note(v)
        text = desc + ((" (%s)" % "; ".join(note)) if note else "")
        if text:
            lines.append("  /** %s */" % text)
        lines.append("  %s%s: %s;" % (ts_key(k), "" if (k, v) in req else "?", ts_type(v)))
    lines.append("}")
    lines.append("")
    desc = " ".join((tool.get("description") or "").split()).replace("*/", "* /")
    lines.append("/** %s */" % desc)
    arg = "args: %s" % iface if req else "args: %s = {}" % iface
    lines.append("export async function %s(%s): Promise<any> {" % (fname, arg))
    lines.append("  return _call(%s, args);" % json.dumps(tool["name"]))
    lines.append("}")
    return fname, "\n".join(lines)


def gen_typescript(tools):
    parts = [ts_function(t) for t in tools]
    return TS_HEADER + "\n" + "\n\n".join(src for _, src in parts) + "\n"


def ts_function_names(tools):
    return [camel(t["name"]) for t in tools]


# ---------------------------------------------------------------- summaries
def summary_py(tools):
    lines = []
    for t in tools:
        req, opt = visible_props(t)
        params = ["%s: %s" % (py_ident(k), py_type(v, True)) for k, v in req]
        params += ["%s: %s = None" % (py_ident(k), py_type(v, True)) for k, v in opt]
        lines.append("%s(%s) - %s" % (py_ident(t["name"]), ", ".join(params), first_sentence(t.get("description"))))
    return "\n".join(lines)


def summary_ts(tools):
    lines = []
    for t in tools:
        req, opt = visible_props(t)
        params = ["%s: %s" % (ts_key(k), ts_type(v)) for k, v in req]
        params += ["%s?: %s" % (ts_key(k), ts_type(v)) for k, v in opt]
        lines.append("%s({%s}) - %s" % (camel(t["name"]), ", ".join(params), first_sentence(t.get("description"))))
    return "\n".join(lines)


def build_all(tools):
    return {
        "pivxel_api.py": gen_python(tools),
        "pivxel_api.ts": gen_typescript(tools),
        "summary_py.txt": summary_py(tools),
        "summary_ts.txt": summary_ts(tools),
        "ts_names.json": json.dumps(ts_function_names(tools)),
    }


def write_all(out_dir, tools):
    os.makedirs(out_dir, exist_ok=True)
    for name, text in build_all(tools).items():
        with open(os.path.join(out_dir, name), "w", encoding="utf-8") as fh:
            fh.write(text)
    return out_dir


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--url", default=DEFAULT_URL)
    ap.add_argument("--out", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "generated"))
    ap.add_argument("--tools-json", help="read a tools/list result from this file instead of Pivxel")
    a = ap.parse_args()
    if a.tools_json:
        with open(a.tools_json, encoding="utf-8") as fh:
            data = json.load(fh)
        tools = data.get("result", data).get("tools", data) if isinstance(data, dict) else data
    else:
        tools = fetch_tools(a.url)
    write_all(a.out, tools)
    print("wrote %d tools to %s" % (len(tools), a.out))


if __name__ == "__main__":
    main()
