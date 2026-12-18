"""Smoke tests against a running Pivxel (skipped when it is not reachable)."""
import os
import shutil
import tempfile
import unittest

from tests.fake import HERE  # noqa: F401  (sets sys.path)
import common
import sandbox
from pngio import read_png

try:
    TOOLS = common.fetch_tools()
except Exception:
    TOOLS = None

CODE = {
    "py": ("create_canvas(width=4, height=4)\n"
           "set_pixels(pixels=[{'x': 0, 'y': 0, 'hex': '#D97757'}, {'x': 1, 'y': 1, 'hex': '#B85C3E'},"
           " {'x': 2, 'y': 2, 'hex': '#E8957A'}, {'x': 3, 'y': 3, 'hex': '#D97757'}])\n"
           "print(export_png(path='live.png'))\n"),
    "ts": ("await createCanvas({width: 4, height: 4});\n"
           "await setPixels({pixels: [{x: 0, y: 0, hex: '#D97757'}, {x: 1, y: 1, hex: '#B85C3E'},"
           " {x: 2, y: 2, hex: '#E8957A'}, {x: 3, y: 3, hex: '#D97757'}]});\n"
           "console.log(await exportPng({path: 'live.png'}));\n"),
}


@unittest.skipUnless(TOOLS, "Pivxel not reachable on 127.0.0.1:3847")
class LiveSmokeTest(unittest.TestCase):
    def test_tool_count(self):
        self.assertEqual(len(TOOLS), 68)

    def _run(self, lang):
        out = tempfile.mkdtemp()
        api = tempfile.mkdtemp()
        doc = "smoke-%s-%d" % (lang, os.getpid())
        try:
            r = sandbox.run_code(lang, CODE[lang], doc, out_dir=out, api_dir=api)
            self.assertIsNone(r["error"], r)
            self.assertEqual([c["name"] for c in r["calls"]], ["create_canvas", "set_pixels", "export_png"])
            png = os.path.join(out, "live.png")
            self.assertTrue(os.path.exists(png), r)
            w, h, px = read_png(png)
            self.assertEqual((w, h), (4, 4))
            self.assertEqual(px[0], (0xD9, 0x77, 0x57, 255))
            self.assertEqual(px[1], (0, 0, 0, 0))
            self.assertEqual(sum(1 for p in px if p[3]), 4)
            # an escaping path must be refused and write nothing
            bad = sandbox.run_code(lang, "export_png(path='/tmp/pivxel_escape.png')" if lang == "py"
                                   else "await exportPng({path: '/tmp/pivxel_escape.png'});", doc,
                                   out_dir=out, api_dir=api)
            self.assertIn("outside the allowed output directory", bad["error"])
            self.assertFalse(os.path.exists("/tmp/pivxel_escape.png"))
        finally:
            common.http_call_tool(common.DEFAULT_URL, "close_document", {"doc": doc})
            shutil.rmtree(out, ignore_errors=True)
            shutil.rmtree(api, ignore_errors=True)

    def test_python(self):
        self._run("py")

    def test_typescript(self):
        self._run("ts")


if __name__ == "__main__":
    unittest.main()
