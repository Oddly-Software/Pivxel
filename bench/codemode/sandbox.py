"""Run model-written Python or TypeScript with no network and no filesystem access.

Python: bubblewrap (read-only /usr etc., tmpfs /tmp, --unshare-all) running python3 -I.
TypeScript: deno run with no --allow-* flags (no net, read, write, env, run, ffi).
The host proxies every RPC line to Pivxel, forcing the doc name and confining paths.
"""
import json
import os
import queue
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen_api  # noqa: E402
from common import (DEFAULT_URL, HERE, CallLog, PivxelProxy, fetch_tools,  # noqa: E402
                    parse_result, result_text)

DENO = os.path.expanduser("~/.deno/bin/deno")
BWRAP = "/usr/bin/bwrap"
MAX_STDOUT = 20000
MAX_CALLS = 500
DEFAULT_API_DIR = os.path.join(HERE, "generated")

PY_RUNNER = r'''
import io, sys, traceback
sys.path.insert(0, "/sandbox")
import pivxel_api
from pivxel_api import *
pivxel_api._open_channel()
import os
_null = os.open(os.devnull, os.O_RDWR)
os.dup2(_null, 0)
os.dup2(_null, 1)
_buf = io.StringIO()
sys.stdout = _buf
sys.stderr = _buf
sys.stdin = io.StringIO("")
_g = {k: getattr(pivxel_api, k) for k in pivxel_api.__all__}
_g["__name__"] = "__main__"
_g["pivxel_api"] = pivxel_api
_err = None
try:
    with open("/sandbox/code.py", encoding="utf-8") as _f:
        _src = _f.read()
    exec(compile(_src, "<code>", "exec"), _g)
except BaseException:
    _tb = traceback.format_exc().splitlines()
    _i = next((i for i, l in enumerate(_tb) if 'File "<code>"' in l), None)
    if _i is not None:
        _tb = _tb[:1] + _tb[_i:]
    else:
        _tb = [l for l in _tb if "runner.py" not in l]
    _err = "\n".join(_tb)
pivxel_api._send({"done": True, "stdout": _buf.getvalue(), "error": _err})
'''

TS_RUNNER = '''import {{ _send, {names} }} from "./pivxel_api.ts";
const _out: string[] = [];
const _fmt = (a: unknown[]) => a.map((x) => (typeof x === "string" ? x : Deno.inspect(x))).join(" ");
for (const k of ["log", "info", "debug", "warn", "error"]) {{
  (console as any)[k] = (...a: unknown[]) => {{ _out.push(_fmt(a)); }};
}}
let _err: string | null = null;
try {{
  await (async () => {{
{code}
  }})();
}} catch (e) {{
  _err = e instanceof Error ? (e.stack ?? String(e)) : String(e);
}}
await _send({{ done: true, stdout: _out.join("\\n"), error: _err }});
'''


def ensure_api(api_dir=None, url=DEFAULT_URL, tools=None):
    """Return a directory holding the generated modules, creating it if needed."""
    api_dir = api_dir or DEFAULT_API_DIR
    if not os.path.exists(os.path.join(api_dir, "pivxel_api.py")):
        gen_api.write_all(api_dir, tools or fetch_tools(url))
    return api_dir


def _bwrap_cmd(rundir):
    cmd = [BWRAP, "--unshare-all", "--die-with-parent", "--new-session", "--clearenv",
           "--setenv", "PATH", "/usr/bin:/bin", "--ro-bind", "/usr", "/usr"]
    for p in ("/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32"):
        if os.path.islink(p):
            cmd += ["--symlink", os.readlink(p), p]
        elif os.path.isdir(p):
            cmd += ["--ro-bind", p, p]
    cmd += ["--ro-bind", rundir, "/sandbox", "--tmpfs", "/tmp", "--dev", "/dev", "--chdir", "/tmp",
            "python3", "-I", "/sandbox/runner.py"]
    return cmd


def _prepare(lang, code, api_dir):
    rundir = tempfile.mkdtemp(prefix="pivxel-run-")
    if lang == "py":
        shutil.copy(os.path.join(api_dir, "pivxel_api.py"), rundir)
        with open(os.path.join(rundir, "code.py"), "w", encoding="utf-8") as fh:
            fh.write(code)
        with open(os.path.join(rundir, "runner.py"), "w", encoding="utf-8") as fh:
            fh.write(PY_RUNNER)
        cmd = _bwrap_cmd(rundir)
        env = None
    elif lang == "ts":
        shutil.copy(os.path.join(api_dir, "pivxel_api.ts"), rundir)
        with open(os.path.join(api_dir, "ts_names.json"), encoding="utf-8") as fh:
            names = ", ".join(json.load(fh))
        entry = os.path.join(rundir, "entry.ts")
        with open(entry, "w", encoding="utf-8") as fh:
            fh.write(TS_RUNNER.format(names=names, code=code))
        cmd = [DENO, "run", "--no-prompt", "--no-config", "--no-remote", "--no-lock",
               "--v8-flags=--max-old-space-size=512", entry]
        env = {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/"),
               "DENO_NO_UPDATE_CHECK": "1", "NO_COLOR": "1"}
    else:
        raise ValueError("lang must be 'py' or 'ts'")
    return rundir, cmd, env


def _kill(proc):
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass
    try:
        proc.kill()
    except ProcessLookupError:
        pass


def _clip(s):
    return s if len(s) <= MAX_STDOUT else s[:MAX_STDOUT] + "\n...[truncated %d chars]" % (len(s) - MAX_STDOUT)


def run_code(lang, code, doc_name, timeout=60, out_dir=None, api_dir=None, url=DEFAULT_URL,
             max_calls=MAX_CALLS, proxy=None, log=None, transport=None):
    """Run code in the sandbox. Returns {stdout, error, calls, duration}.

    out_dir is where save/export paths are confined (default: a fresh temp dir).
    proxy/transport are injectable for tests.
    """
    t0 = time.time()
    api_dir = ensure_api(api_dir, url)
    if out_dir is None:
        out_dir = tempfile.mkdtemp(prefix="pivxel-out-")
    os.makedirs(out_dir, exist_ok=True)
    proxy = proxy or PivxelProxy(doc_name, out_dir, url=url, log=log or CallLog(None), transport=transport)
    rundir, cmd, env = _prepare(lang, code, api_dir)
    calls = []
    result = {"stdout": "", "error": None}
    try:
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                text=True, encoding="utf-8", errors="replace", env=env,
                                cwd=rundir, start_new_session=True)
    except OSError as exc:
        shutil.rmtree(rundir, ignore_errors=True)
        return {"stdout": "", "error": "failed to start sandbox: %s" % exc, "calls": [], "duration": time.time() - t0}

    lines = queue.Queue()
    err_chunks = []

    def pump_out():
        for ln in proc.stdout:
            lines.put(ln)
        lines.put(None)

    def pump_err():
        for ln in proc.stderr:
            if sum(map(len, err_chunks)) < 20000:
                err_chunks.append(ln)

    threading.Thread(target=pump_out, daemon=True).start()
    threading.Thread(target=pump_err, daemon=True).start()

    deadline = t0 + timeout
    done = None
    stray = []
    try:
        while True:
            remaining = deadline - time.time()
            if remaining <= 0:
                result["error"] = "Timeout: code did not finish within %ss" % timeout
                _kill(proc)
                break
            try:
                ln = lines.get(timeout=min(remaining, 1.0))
            except queue.Empty:
                continue
            if ln is None:
                break
            try:
                msg = json.loads(ln)
            except ValueError:
                stray.append(ln)
                continue
            if not isinstance(msg, dict):
                continue
            if msg.get("done"):
                done = msg
                break
            if "call" in msg:
                reply = _handle_call(msg, proxy, calls, max_calls)
                try:
                    proc.stdin.write(json.dumps(reply) + "\n")
                    proc.stdin.flush()
                except (BrokenPipeError, OSError):
                    break
    finally:
        if done is None and result["error"] is None:
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                _kill(proc)
            err = "".join(err_chunks).strip() or "".join(stray).strip()
            result["error"] = "sandbox exited without finishing: %s" % (err or "no output")
        elif done is not None:
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                pass
        _kill(proc)
        shutil.rmtree(rundir, ignore_errors=True)
    if done is not None:
        result["stdout"] = _clip(done.get("stdout") or "")
        result["error"] = done.get("error")
    return {"stdout": result["stdout"], "error": result["error"], "calls": calls,
            "duration": time.time() - t0}


def _handle_call(msg, proxy, calls, max_calls):
    name = msg.get("call")
    args = msg.get("args") if isinstance(msg.get("args"), dict) else {}
    t = time.time()
    if len(calls) >= max_calls:
        reply = {"ok": False, "error": "call limit of %d reached" % max_calls}
        res = None
    else:
        res = proxy.call(name, args)
        if res.get("isError"):
            reply = {"ok": False, "error": result_text(res)}
        else:
            reply = {"ok": True, "result": parse_result(res)}
    calls.append({"name": name, "args": json.dumps(args)[:300], "ok": reply["ok"],
                  "ms": int((time.time() - t) * 1000), "error": None if reply["ok"] else reply["error"][:300]})
    return reply


def format_result(r):
    """Text shown to the model for one run."""
    parts = []
    if r["stdout"]:
        parts.append(r["stdout"])
    if r["error"]:
        parts.append("ERROR:\n" + r["error"])
    if not parts:
        parts.append("(no output; %d Pivxel calls made)" % len(r["calls"]))
    return "\n".join(parts)
