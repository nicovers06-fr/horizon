from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from relief_coverage import compare


class CoverageTest(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.textures = self.root / "assets/minecraft/textures"
        (self.textures / "block").mkdir(parents=True)
        (self.textures / "entity").mkdir()
        (self.root / "horizon-resources.json").touch()

    def gate(self):
        return subprocess.run(
            [sys.executable, str(Path(__file__).with_name("relief_coverage.py")),
             str(self.root), "--require-complete"],
            capture_output=True, check=False,
        )

    def test_release_gate_counts_uncovered_families(self):
        (self.textures / "block/stone.png").touch()
        (self.textures / "entity/cow.png").touch()
        (self.textures / "block/stone.png.mcmeta").touch()
        report = compare(self.root)
        self.assertEqual((report["base"], report["relief"], report["fallback"]), (2, 1, 1))
        self.assertEqual(report["fallback_by_family"], {"entity": 1})
        self.assertEqual(report["missing"], ["entity/cow.png"])
        self.assertEqual(self.gate().returncode, 1)

    def test_covered_sample_passes_without_decoding_pixels(self):
        source = self.textures / "block/stone.png"
        source.write_bytes(b"not an image")
        (self.textures / "entity/link.png").symlink_to(source)
        self.assertEqual(self.gate().returncode, 0)
        self.assertEqual(compare(self.root)["base"], 1)

    def test_identical_basenames_are_not_confused_between_blocks_and_items(self):
        (self.textures / "item").mkdir()
        (self.textures / "item/iron_pickaxe.png").touch()
        (self.textures / "block/iron_pickaxe.png").touch()
        report = compare(self.root)
        self.assertEqual(report["relief"], 1)
        self.assertEqual(report["missing"], ["block/iron_pickaxe.png"])

    def test_empty_input_is_not_full_coverage(self):
        self.assertEqual(self.gate().returncode, 2)


if __name__ == "__main__":
    unittest.main()
