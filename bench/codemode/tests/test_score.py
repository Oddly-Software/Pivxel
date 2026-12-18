import math
import os
import random
import shutil
import tempfile
import unittest

import pngio
import score

TERRA = (0xD9, 0x77, 0x57, 255)
CLEAR = (0, 0, 0, 0)


def star(n=32, rays=8, color=TERRA):
    """Draw a symmetric starburst."""
    px = [CLEAR] * (n * n)
    c = (n - 1) / 2
    for y in range(n):
        for x in range(n):
            dx, dy = x - c, y - c
            r = math.hypot(dx, dy)
            if r < 2:
                px[y * n + x] = color
                continue
            ang = math.atan2(dy, dx)
            step = 2 * math.pi / rays
            off = abs((ang + step / 2) % step - step / 2)
            if r < n / 2 and off * r < max(0.8, 2.5 * (1 - r / (n / 2))):
                px[y * n + x] = color
    return px


def save(path, px, n=32, scale=1):
    big = []
    for y in range(n * scale):
        for x in range(n * scale):
            big.append(px[(y // scale) * n + x // scale])
    pngio.write_png(path, n * scale, n * scale, bytes(v for p in big for v in p))


class ScoreTest(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp()
        self.png = os.path.join(self.d, "art.png")

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def test_good_star_passes(self):
        save(self.png, star())
        m = score.score_png(self.png)
        self.assertTrue(m["pass"], m)
        self.assertGreater(m["symmetry"], 0.95)
        self.assertGreater(m["radial_symmetry"], 0.6)
        self.assertTrue(m["centred"])
        self.assertGreaterEqual(m["opaque"], 60)
        self.assertGreater(m["palette_frac"], 0.95)

    def test_scaled_png_is_downsampled(self):
        save(self.png, star(), scale=4)
        m = score.score_png(self.png)
        self.assertTrue(m["pass"], m)
        self.assertEqual((m["width"], m["height"]), (128, 128))

    def test_missing_file(self):
        m = score.score_png(self.png)
        self.assertFalse(m["exists"])
        self.assertFalse(m["pass"])

    def test_wrong_size(self):
        pngio.write_png(self.png, 20, 20, bytes([217, 119, 87, 255]) * 400)
        m = score.score_png(self.png)
        self.assertFalse(m["size_ok"])
        self.assertFalse(m["pass"])

    def test_too_few_pixels(self):
        px = [CLEAR] * 1024
        for i in range(10):
            px[i] = TERRA
        save(self.png, px)
        m = score.score_png(self.png)
        self.assertEqual(m["opaque"], 10)
        self.assertFalse(m["pass"])

    def test_wrong_colors_fail(self):
        save(self.png, star(color=(0, 0, 255, 255)))
        m = score.score_png(self.png)
        self.assertLess(m["palette_frac"], 0.1)
        self.assertFalse(m["pass"])

    def test_stars_8_10_12_rays_pass(self):
        for rays in (8, 10, 12):
            save(self.png, star(rays=rays))
            m = score.score_png(self.png)
            self.assertTrue(m["pass"], (rays, m))
            self.assertGreaterEqual(m["radial_symmetry"], score.MIN_RADIAL)

    def test_offset_square_fails(self):
        px = [CLEAR] * 1024
        for y in range(2, 16):
            for x in range(2, 16):
                px[y * 32 + x] = TERRA
        save(self.png, px)
        m = score.score_png(self.png)
        self.assertFalse(m["centred"])
        self.assertFalse(m["pass"])

    def test_noise_fails(self):
        rng = random.Random(1)
        px = [TERRA if rng.random() < 0.3 else CLEAR for _ in range(1024)]
        save(self.png, px)
        m = score.score_png(self.png)
        self.assertLess(m["radial_symmetry"], score.MIN_RADIAL)
        self.assertFalse(m["pass"])

    def test_single_line_fails(self):
        px = [CLEAR] * 1024
        for x in range(2, 30):
            px[16 * 32 + x] = TERRA
        px[15 * 32 + 2:15 * 32 + 30] = [TERRA] * 28
        px[14 * 32 + 2:14 * 32 + 30] = [TERRA] * 28
        px[13 * 32 + 2:13 * 32 + 30] = [TERRA] * 28
        px[12 * 32 + 2:12 * 32 + 30] = [TERRA] * 28
        save(self.png, px)
        m = score.score_png(self.png)
        self.assertLess(m["radial_symmetry"], score.MIN_RADIAL)
        self.assertFalse(m["pass"])

    def test_filled_canvas_fails(self):
        save(self.png, [TERRA] * 1024)
        m = score.score_png(self.png)
        self.assertFalse(m["corners_clear"])
        self.assertFalse(m["pass"])

    def test_filled_centre_block_fails(self):
        px = [CLEAR] * 1024
        for y in range(4, 28):
            for x in range(4, 28):
                px[y * 32 + x] = TERRA
        save(self.png, px)
        m = score.score_png(self.png)
        self.assertGreater(m["opaque_frac"], 0.55)
        self.assertFalse(m["pass"])

    def test_full_background_with_lines_fails(self):
        px = [TERRA] * 1024
        for i in range(32):
            px[16 * 32 + i] = (0xB8, 0x5C, 0x3E, 255)
            px[i * 32 + 16] = (0xB8, 0x5C, 0x3E, 255)
        save(self.png, px)
        m = score.score_png(self.png)
        self.assertFalse(m["pass"])

    def test_thin_8_ray_star_passes(self):
        px = [CLEAR] * 1024
        c = 15.5
        step = math.pi / 4
        for y in range(32):
            for x in range(32):
                dx, dy = x - c, y - c
                r = math.hypot(dx, dy)
                off = abs((math.atan2(dy, dx) + step / 2) % step - step / 2)
                if r < 15.5 and off * r < 0.9:
                    px[y * 32 + x] = TERRA
        save(self.png, px)
        m = score.score_png(self.png)
        self.assertTrue(m["corners_clear"])
        self.assertTrue(m["pass"], m)

    def test_score_run_needs_project(self):
        save(self.png, star())
        self.assertFalse(score.score_run(self.d)["success"])
        open(os.path.join(self.d, "art.pivxel"), "w").close()
        self.assertTrue(score.score_run(self.d)["success"])

    def test_png_reader_matches_pil_if_available(self):
        try:
            from PIL import Image
        except ImportError:
            self.skipTest("PIL missing")
        im = Image.new("RGBA", (32, 32), (0, 0, 0, 0))
        for i in range(32):
            im.putpixel((i, i), (10 + i, 20, 30, 255))
        im.save(self.png)
        w, h, px = pngio.read_png(self.png)
        self.assertEqual((w, h), (32, 32))
        self.assertEqual(px[5 * 32 + 5], (15, 20, 30, 255))
        self.assertEqual(px[1], (0, 0, 0, 0))


if __name__ == "__main__":
    unittest.main()
