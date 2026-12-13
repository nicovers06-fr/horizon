#!/usr/bin/env python3
import importlib.util
from pathlib import Path
import struct
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("check_runtime", Path(__file__).with_name("check-runtime.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def fixture(alignment=0x4000, machine=183):
    header = bytearray(64)
    header[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into("<HHI", header, 16, 3, machine, 1)
    struct.pack_into("<Q", header, 32, 64)
    struct.pack_into("<HH", header, 54, 56, 1)
    return bytes(header) + struct.pack("<IIQQQQQQ", 1, 5, 0, 0, 0, 120, 120, alignment)


class RuntimeAbi(unittest.TestCase):
    def test_bad_segment_or_machine_is_rejected(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "libjvm.so"
            path.write_bytes(fixture(0x1000))
            with self.assertRaisesRegex(ValueError, "16 KiB"):
                audit.inspect_elf(path)
            path.write_bytes(fixture(machine=62))
            with self.assertRaisesRegex(ValueError, "AArch64"):
                audit.inspect_elf(path)
            path.write_bytes(fixture())
            audit.inspect_elf(path)

    def test_required_libraries_cannot_be_substituted_by_a_link(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "release").write_text('JAVA_VERSION="25.0.5"\n', encoding="utf-8")
            for name in audit.REQUIRED:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(fixture())
            (root / "lib/modules").write_bytes(b"fixture")
            self.assertEqual(audit.audit(root), (len(audit.REQUIRED), []))
            path = root / "lib/libjli.so"
            path.unlink()
            path.symlink_to("libjava.so")
            self.assertTrue(any("linked" in error for error in audit.audit(root)[1]))


if __name__ == "__main__":
    unittest.main()
