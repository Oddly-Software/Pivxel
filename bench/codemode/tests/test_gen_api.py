import importlib.util
import json
import os
import shutil
import subprocess
import tempfile
import unittest

from tests.fake import FAKE_TOOLS
import gen_api

DENO = os.path.expanduser("~/.deno/bin/deno")


def rd(path):
    with open(path, encoding="utf-8") as fh:
        return fh.read()


class GenApiTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        gen_api.write_all(self.dir, FAKE_TOOLS)

    def tearDown(self):
        shutil.rmtree(self.dir, ignore_errors=True)

    def load_py(self):
        spec = importlib.util.spec_from_file_location("pivxel_api_fake", os.path.join(self.dir, "pivxel_api.py"))
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        return mod

    def test_files_written(self):
        for f in ("pivxel_api.py", "pivxel_api.ts", "summary_py.txt", "summary_ts.txt", "ts_names.json"):
            self.assertTrue(os.path.exists(os.path.join(self.dir, f)), f)

    def test_python_module_functions_and_signatures(self):
        mod = self.load_py()
        self.assertEqual(len(mod.__all__), len(FAKE_TOOLS) + 1)  # + PivxelError
        import inspect
        sig = inspect.signature(mod.create_canvas)
        self.assertNotIn("doc", sig.parameters)
        self.assertEqual(list(sig.parameters)[:2], ["width", "height"])
        self.assertEqual(sig.parameters["bg_color"].kind, inspect.Parameter.KEYWORD_ONLY)
        self.assertIn("class_", inspect.signature(mod.mirror).parameters)
        self.assertIn("Canvas width", mod.create_canvas.__doc__)
        self.assertIn("range 1..512", mod.create_canvas.__doc__)
        self.assertEqual(sig.parameters["width"].annotation, "int" if isinstance(sig.parameters["width"].annotation, str) else int)

    def test_python_call_builds_rpc_and_maps_keyword_names(self):
        mod = self.load_py()
        sent = []
        mod._call = lambda name, args: sent.append((name, args)) or "r"
        self.assertEqual(mod.mirror(axis="x", class_=True), "r")
        self.assertEqual(sent[0], ("mirror", {"axis": "x", "class": True}))
        mod.create_canvas(10, 20)
        self.assertEqual(sent[1][1]["width"], 10)

    def test_python_no_doc_anywhere_in_signatures(self):
        src = rd(os.path.join(self.dir, "pivxel_api.py"))
        self.assertNotIn('"doc"', src)

    def test_typescript_module(self):
        src = rd(os.path.join(self.dir, "pivxel_api.ts"))
        self.assertIn("export async function createCanvas(args: CreateCanvasArgs)", src)
        self.assertIn("export interface SetPixelsArgs", src)
        self.assertIn("width: number;", src)
        self.assertIn("bg_color?: string;", src)
        self.assertIn('axis?: "x" | "y" | "both";', src)
        self.assertIn("/** Initialize a new pixel canvas.", src)
        self.assertNotIn("doc", src.split("export interface")[1])
        names = json.loads(rd(os.path.join(self.dir, "ts_names.json")))
        self.assertIn("setPixels", names)

    @unittest.skipUnless(os.path.exists(DENO), "deno missing")
    def test_typescript_type_checks(self):
        r = subprocess.run([DENO, "check", os.path.join(self.dir, "pivxel_api.ts")], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_summaries_are_compact_and_hide_doc(self):
        py = rd(os.path.join(self.dir, "summary_py.txt")).splitlines()
        ts = rd(os.path.join(self.dir, "summary_ts.txt")).splitlines()
        self.assertEqual(len(py), len(FAKE_TOOLS))
        self.assertEqual(len(ts), len(FAKE_TOOLS))
        self.assertTrue(py[0].startswith("create_canvas(width: int, height: int, bg_color: str = None)"))
        self.assertIn("Initialize a new pixel canvas.", py[0])
        self.assertNotIn("Second sentence", py[0])
        self.assertTrue(ts[1].startswith("setPixels({pixels: { x: number; y: number; hex: string }[]})"))
        self.assertFalse(any("doc" in ln.split(" - ")[0] for ln in py + ts))


if __name__ == "__main__":
    unittest.main()
