"""Offline tests of the live solo harness's evidence, never a fake game."""
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from native_solo_copy_e2e import lock_is_held, world_digest


class Evidence(unittest.TestCase):
    def test_digest_tracks_relative_paths_and_content_and_refuses_symlinks(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            source = root / "source"
            (source / "region").mkdir(parents=True)
            data = source / "region" / "r.0.0.mca"
            data.write_bytes(b"fixture")
            initial = world_digest(source)
            copy = root / "copy"
            shutil.copytree(source, copy)
            self.assertEqual(world_digest(copy), initial)
            copied_file = copy / "region" / data.name
            copied_file.write_bytes(b"edited")
            self.assertNotEqual(world_digest(copy), initial)
            self.assertEqual(world_digest(source), initial)
            copied_file.unlink()
            copied_file.symlink_to(data)
            with self.assertRaisesRegex(RuntimeError, "unexpected save entry"):
                world_digest(copy)

    def test_probe_detects_lock_from_another_process_and_release(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "session.lock"
            path.touch()
            for mechanism in ("lockf", "flock"):
                with self.subTest(mechanism=mechanism):
                    script = (
                        "import fcntl, sys;"
                        "f = open(sys.argv[1], 'r+b');"
                        "getattr(fcntl, sys.argv[2])(f, fcntl.LOCK_EX);"
                        "print('locked', flush=True);"
                        "sys.stdin.read()"
                    )
                    with subprocess.Popen(
                        [sys.executable, "-c", script, str(path), mechanism],
                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                    ) as child:
                        try:
                            self.assertEqual(child.stdout.readline().strip(), "locked")
                            self.assertTrue(lock_is_held(path))
                        finally:
                            child.stdin.close()
                            child.wait(timeout=5)
                    self.assertFalse(lock_is_held(path))


if __name__ == "__main__":
    unittest.main()
