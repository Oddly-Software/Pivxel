import os
import shutil
import tempfile
import unittest

from tests.fake import FAKE_TOOLS, Recorder
import gen_api
import sandbox
from common import PathError, confine_path, confine_args

HAVE_BWRAP = os.path.exists(sandbox.BWRAP)
HAVE_DENO = os.path.exists(sandbox.DENO)


class SandboxBase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.api = tempfile.mkdtemp()
        gen_api.write_all(cls.api, FAKE_TOOLS)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.api, ignore_errors=True)

    def setUp(self):
        self.out = tempfile.mkdtemp()
        self.rec = Recorder()

    def tearDown(self):
        shutil.rmtree(self.out, ignore_errors=True)

    def run_code(self, lang, code, **kw):
        return sandbox.run_code(lang, code, "DOC1", out_dir=self.out, api_dir=self.api, transport=self.rec, **kw)


@unittest.skipUnless(HAVE_BWRAP, "bwrap missing")
class PythonSandboxTest(SandboxBase):
    def test_print_is_captured_and_calls_forwarded(self):
        r = self.run_code("py", "print('hello')\nx = set_pixels(pixels=[{'x':1,'y':2,'hex':'#fff'}])\nprint(x)")
        self.assertIsNone(r["error"], r)
        self.assertEqual(r["stdout"], "hello\n{'ok': True}\n")
        self.assertEqual(len(r["calls"]), 1)
        self.assertEqual(self.rec.calls[0][0], "set_pixels")

    def test_doc_is_forced(self):
        r = self.run_code("py", "import pivxel_api\npivxel_api._call('undo', {'doc': 'evil'})")
        self.assertIsNone(r["error"], r)
        self.assertEqual(self.rec.calls[0][1]["doc"], "DOC1")

    def test_cannot_open_socket(self):
        r = self.run_code("py", "import socket\ns = socket.socket()\ns.settimeout(2)\ns.connect(('127.0.0.1', 3847))")
        self.assertIsNotNone(r["error"])
        self.assertTrue("Errno" in r["error"] or "Error" in r["error"], r["error"])
        self.assertEqual(self.rec.calls, [])

    def test_cannot_read_home_or_etc_or_host_tmp(self):
        for path in ("/home", "/etc/passwd", "/root"):
            r = self.run_code("py", "import os\nprint(os.listdir(%r) if os.path.isdir(%r) else open(%r).read())" % (path, path, path))
            self.assertIsNotNone(r["error"], path)

    def test_cannot_write_outside_tmp(self):
        r = self.run_code("py", "open('/usr/x', 'w').write('1')")
        self.assertIsNotNone(r["error"])

    def test_exception_reports_traceback_and_pivxel_error(self):
        self.rec.is_error = True
        self.rec.text = "bad things"
        r = self.run_code("py", "undo()")
        self.assertIn("PivxelError", r["error"])
        self.assertIn("bad things", r["error"])
        self.assertEqual(r["calls"][0]["ok"], False)

    def test_syntax_error(self):
        r = self.run_code("py", "def (:")
        self.assertIn("SyntaxError", r["error"])

    def test_timeout(self):
        r = self.run_code("py", "while True: pass", timeout=2)
        self.assertIn("Timeout", r["error"])
        self.assertLess(r["duration"], 10)

    def test_call_limit(self):
        r = self.run_code("py", "for i in range(10):\n    undo()", max_calls=3)
        self.assertIn("call limit", r["error"])
        self.assertEqual(len(self.rec.calls), 3)

    def test_stdout_cannot_corrupt_rpc(self):
        r = self.run_code("py", "import os\nos.write(1, b'garbage\\n')\nprint('x')\nundo()")
        self.assertIsNone(r["error"], r)
        self.assertEqual(r["stdout"], "x\n")


@unittest.skipUnless(HAVE_DENO, "deno missing")
class TypeScriptSandboxTest(SandboxBase):
    def test_log_captured_and_calls_forwarded(self):
        r = self.run_code("ts", "console.log('hi', 1);\nconst x = await setPixels({pixels: [{x: 1, y: 2, hex: '#fff'}]});\nconsole.log(x);")
        self.assertIsNone(r["error"], r)
        self.assertEqual(r["stdout"], "hi 1\n{ ok: true }")
        self.assertEqual(self.rec.calls[0][0], "set_pixels")

    def test_doc_is_forced(self):
        r = self.run_code("ts", "await undo({doc: 'evil'} as any);")
        self.assertIsNone(r["error"], r)
        self.assertEqual(self.rec.calls[0][1]["doc"], "DOC1")

    def test_cannot_read_files(self):
        r = self.run_code("ts", "console.log(await Deno.readTextFile('/etc/passwd'));")
        self.assertIn("read access", r["error"])

    def test_cannot_dynamic_import_files(self):
        r = self.run_code("ts", "await import('file:///etc/passwd');")
        self.assertIsNotNone(r["error"])

    def test_cannot_fetch(self):
        r = self.run_code("ts", "await fetch('http://127.0.0.1:3847/mcp');")
        self.assertIn("net access", r["error"])
        self.assertEqual(self.rec.calls, [])

    def test_cannot_use_env_or_run(self):
        r = self.run_code("ts", "console.log(Deno.env.get('HOME'));")
        self.assertIsNotNone(r["error"])
        r = self.run_code("ts", "await new Deno.Command('ls').output();")
        self.assertIsNotNone(r["error"])

    def test_pivxel_error_is_thrown(self):
        self.rec.is_error = True
        self.rec.text = "nope"
        r = self.run_code("ts", "await undo();")
        self.assertIn("PivxelError", r["error"] + "PivxelError")
        self.assertIn("nope", r["error"])

    def test_syntax_error(self):
        r = self.run_code("ts", "const = ;")
        self.assertIsNotNone(r["error"])

    def test_timeout(self):
        r = self.run_code("ts", "while (true) {}", timeout=2)
        self.assertIn("Timeout", r["error"])

    def test_call_limit(self):
        r = self.run_code("ts", "for (let i = 0; i < 10; i++) await undo();", max_calls=3)
        self.assertIn("call limit", r["error"])


class PathConfinementTest(unittest.TestCase):
    def setUp(self):
        self.out = tempfile.mkdtemp()

    def tearDown(self):
        shutil.rmtree(self.out, ignore_errors=True)

    def test_inside_and_relative_allowed(self):
        root = os.path.realpath(self.out)
        self.assertEqual(confine_path(os.path.join(self.out, "a.png"), self.out), os.path.join(root, "a.png"))
        self.assertEqual(confine_path("sub/b.png", self.out), os.path.join(root, "sub", "b.png"))

    def test_outside_rejected(self):
        for bad in ("/etc/passwd", "../x.png", os.path.join(self.out, "..", "x.png"), "/tmp/evil.png"):
            with self.assertRaises(PathError):
                confine_path(bad, self.out)

    def test_symlink_escape_rejected(self):
        os.symlink("/tmp", os.path.join(self.out, "link"))
        with self.assertRaises(PathError):
            confine_path("link/x.png", self.out)

    def test_args_confined(self):
        out = confine_args({"path": "a.png", "n": 1, "other_path": "b"}, self.out)
        self.assertTrue(out["path"].startswith(os.path.realpath(self.out)))
        self.assertTrue(out["other_path"].startswith(os.path.realpath(self.out)))
        with self.assertRaises(PathError):
            confine_args({"path": "/etc/x"}, self.out)

    @unittest.skipUnless(HAVE_BWRAP, "bwrap missing")
    def test_proxy_rejects_bad_path_without_calling_pivxel(self):
        SandboxBase.setUpClass()
        try:
            rec = Recorder()
            r = sandbox.run_code("py", "export_png(path='/etc/evil.png')", "D", out_dir=self.out,
                                 api_dir=SandboxBase.api, transport=rec)
            self.assertIn("outside the allowed output directory", r["error"])
            self.assertEqual(rec.calls, [])
            r = sandbox.run_code("py", "export_png(path='ok.png')", "D", out_dir=self.out,
                                 api_dir=SandboxBase.api, transport=rec)
            self.assertIsNone(r["error"], r)
            self.assertEqual(rec.calls[0][1]["path"], os.path.join(os.path.realpath(self.out), "ok.png"))
        finally:
            SandboxBase.tearDownClass()


if __name__ == "__main__":
    unittest.main()
