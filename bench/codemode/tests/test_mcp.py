import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

from tests.fake import FAKE_TOOLS, HERE, Recorder
import gen_api
from backend import Backend
from driver_local import run_local, to_openai_tools
from sandbox import BWRAP


class StdioClient:
    def __init__(self, args):
        self.p = subprocess.Popen([sys.executable] + args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, text=True)
        self.n = 0

    def send(self, method, params=None, notify=False):
        msg = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            msg["params"] = params
        if not notify:
            self.n += 1
            msg["id"] = self.n
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()
        if notify:
            return None
        return json.loads(self.p.stdout.readline())

    def close(self):
        self.p.stdin.close()
        self.p.wait(timeout=10)
        self.p.stdout.close()
        self.p.stderr.close()


class McpServersTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp()
        cls.tools_json = os.path.join(cls.tmp, "tools.json")
        with open(cls.tools_json, "w") as fh:
            json.dump(FAKE_TOOLS, fh)
        cls.api = os.path.join(cls.tmp, "api")
        gen_api.write_all(cls.api, FAKE_TOOLS)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def test_codemode_round_trip(self):
        for lang, tool, marker in (("py", "run_python", "create_canvas("), ("ts", "run_typescript", "createCanvas(")):
            c = StdioClient([os.path.join(HERE, "codemode_mcp.py"), "--lang", lang, "--doc", "D", "--out-dir", self.tmp,
                             "--api-dir", self.api, "--tools-json", self.tools_json])
            try:
                init = c.send("initialize", {"protocolVersion": "2025-03-26", "capabilities": {}})
                self.assertEqual(init["result"]["protocolVersion"], "2025-03-26")
                self.assertIn("tools", init["result"]["capabilities"])
                c.send("notifications/initialized", notify=True)  # must not produce a reply
                lst = c.send("tools/list")
                tools = lst["result"]["tools"]
                self.assertEqual([t["name"] for t in tools], [tool])
                self.assertIn(marker, tools[0]["description"])
                self.assertEqual(tools[0]["inputSchema"]["required"], ["code"])
                bad = c.send("tools/call", {"name": tool, "arguments": {}})
                self.assertTrue(bad["result"]["isError"])
                self.assertEqual(c.send("nope")["error"]["code"], -32601)
            finally:
                c.close()

    @unittest.skipUnless(os.path.exists(BWRAP), "bwrap missing")
    def test_codemode_runs_code_through_server(self):
        c = StdioClient([os.path.join(HERE, "codemode_mcp.py"), "--lang", "py", "--doc", "D", "--out-dir", self.tmp,
                         "--api-dir", self.api, "--tools-json", self.tools_json, "--url", "http://127.0.0.1:9/mcp",
                         "--log", os.path.join(self.tmp, "log.jsonl")])
        try:
            res = c.send("tools/call", {"name": "run_python", "arguments": {"code": "print(1+1)"}})["result"]
            self.assertFalse(res["isError"])
            self.assertEqual(res["content"][0]["text"].strip(), "2")
        finally:
            c.close()
        entries = [json.loads(x) for x in open(os.path.join(self.tmp, "log.jsonl"))]
        self.assertEqual(entries[0]["type"], "tool_call")

    def test_doc_proxy_hides_doc_in_schemas(self):
        c = StdioClient([os.path.join(HERE, "mcp_doc_proxy.py"), "--doc", "D", "--out-dir", self.tmp,
                         "--tools-json", self.tools_json])
        try:
            c.send("initialize", {})
            tools = c.send("tools/list")["result"]["tools"]
            self.assertEqual(len(tools), len(FAKE_TOOLS))
            for t in tools:
                self.assertNotIn("doc", t["inputSchema"].get("properties", {}))
        finally:
            c.close()

    def test_backend_mcp_forces_doc_and_confines_paths(self):
        rec = Recorder()
        be = Backend("mcp", "D9", self.tmp, tools=FAKE_TOOLS, transport=rec, log_path=os.path.join(self.tmp, "b.jsonl"))
        be.call("undo", {"doc": "evil"})
        self.assertEqual(rec.calls[0][1]["doc"], "D9")
        res = be.call("export_png", {"path": "/etc/x.png"})
        self.assertTrue(res["isError"])
        self.assertEqual(len(rec.calls), 1)
        res = be.call("export_png", {"path": "art.png"})
        self.assertFalse(res["isError"])
        self.assertEqual(rec.calls[1][1]["path"], os.path.join(os.path.realpath(self.tmp), "art.png"))
        self.assertEqual((be.tool_calls, be.tool_errors), (3, 1))
        self.assertTrue(os.path.exists(os.path.join(self.tmp, "b.jsonl")))


class LocalDriverTest(unittest.TestCase):
    def test_loop_with_fake_model(self):
        tmp = tempfile.mkdtemp()
        try:
            rec = Recorder()
            be = Backend("mcp", "D", tmp, tools=FAKE_TOOLS, transport=rec)
            replies = [
                {"choices": [{"message": {"content": None, "tool_calls": [
                    {"id": "1", "function": {"name": "undo", "arguments": "{}"}},
                    {"id": "2", "function": {"name": "undo", "arguments": "not json"}}]}}],
                 "usage": {"prompt_tokens": 100, "completion_tokens": 10}},
                {"choices": [{"message": {"content": "done"}}], "usage": {"prompt_tokens": 150, "completion_tokens": 5}},
            ]
            seen = []

            def chat_fn(payload):
                seen.append(payload)
                return replies[len(seen) - 1]

            m = run_local("http://x", "Arc-Engine", "mcp", tmp, "D", backend=be, chat_fn=chat_fn)
            self.assertEqual((m["input_tokens"], m["output_tokens"], m["turns"]), (250, 15, 2))
            self.assertEqual((m["tool_calls"], m["tool_errors"]), (2, 1))
            self.assertEqual(seen[0]["temperature"], 0.2)
            self.assertEqual(seen[0]["tools"][0]["type"], "function")
            self.assertNotIn("doc", seen[0]["tools"][0]["function"]["parameters"].get("properties", {}))
            self.assertFalse(m["is_error"])
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_max_turns(self):
        tmp = tempfile.mkdtemp()
        try:
            be = Backend("mcp", "D", tmp, tools=FAKE_TOOLS, transport=Recorder())
            reply = {"choices": [{"message": {"tool_calls": [{"id": "1", "function": {"name": "undo", "arguments": "{}"}}]}}]}
            m = run_local("http://x", "m", "mcp", tmp, "D", backend=be, chat_fn=lambda p: reply, max_turns=3)
            self.assertEqual(m["turns"], 3)
            self.assertTrue(m["is_error"])
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
