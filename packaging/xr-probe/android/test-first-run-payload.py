#!/usr/bin/env python3
from pathlib import Path
import runpy
import tempfile
import unittest
import zipfile

append = runpy.run_path(str(Path(__file__).with_name("append-first-run-payload.py")))["append"]


class PayloadTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.jvm = self.root / "jvm"
        self.exporters = self.root / "exporters"
        self.apk = self.root / "base.apk"
        with zipfile.ZipFile(self.apk, "w") as apk:
            apk.writestr("AndroidManifest.xml", b"fixture")
        for file in ("libhorizon_java.so", "libjava.so", "libjvm.so"):
            self.write(self.jvm, "lib/arm64-v8a/" + file, b"fixture")
            if file != "libhorizon_java.so":
                self.write(self.jvm, "assets/links/" + file, b"")
        for path in ("runtime/modules", "runtime/jvm.cfg", "conf/security/java.security"):
            self.write(self.jvm, "assets/" + path, b"fixture")
        for entry in ("research-lock.json", "crates/horizon-prepare/src/exporters.rs", "exporters/manifest.json",
                      "exporters/client/dev/horizonlab/parity/Client.class",
                      "exporters/server/dev/horizonlab/parity/Server.class"):
            self.write(self.exporters, entry, b"fixture")

    @staticmethod
    def write(root, relative, data):
        file = root / relative
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(data)

    def test_native_libs_are_stored_and_data_use_signed_asset_namespace(self):
        append(self.apk, self.jvm, self.exporters)
        with zipfile.ZipFile(self.apk) as apk:
            self.assertIsNone(apk.testzip())
            self.assertEqual(apk.getinfo("lib/arm64-v8a/libjvm.so").compress_type, zipfile.ZIP_STORED)
            self.assertEqual(apk.getinfo("assets/first-run/jvm/runtime/modules").compress_type, zipfile.ZIP_DEFLATED)
            self.assertEqual(apk.read("assets/first-run/horizon/research-lock.json"), b"fixture")
            self.assertEqual(apk.read("assets/first-run/jvm/links/libjvm.so"), b"")
            index = apk.read("assets/first-run/payload-v1.tsv").decode().splitlines()
            self.assertEqual(index.pop(0), "horizon-first-run-v1")
            entries = dict((path, int(size)) for size, path in (line.split("\t") for line in index))
            self.assertEqual(entries, {item.filename.removeprefix("assets/first-run/"): item.file_size
                               for item in apk.infolist() if item.filename.startswith("assets/first-run/")
                               and not item.filename.endswith("/payload-v1.tsv")})

    def test_foreign_minecraft_archive_does_not_change_apk(self):
        self.write(self.exporters, "exporters/client/dev/horizonlab/parity/client.jar", b"foreign")
        original = self.apk.read_bytes()
        with self.assertRaisesRegex(ValueError, "unexpected exporter asset"):
            append(self.apk, self.jvm, self.exporters)
        self.assertEqual(self.apk.read_bytes(), original)

    def test_native_bytes_in_asset_rejected(self):
        self.write(self.jvm, "assets/links/libjvm.so", b"foreign")
        with self.assertRaisesRegex(ValueError, "invalid JVM link marker"):
            append(self.apk, self.jvm, self.exporters)

    def test_existing_entry_refused(self):
        append(self.apk, self.jvm, self.exporters)
        with self.assertRaisesRegex(ValueError, "APK already has staged entries"):
            append(self.apk, self.jvm, self.exporters)

    def test_symlink_refused(self):
        (self.exporters / "bad").symlink_to(self.apk)
        with self.assertRaisesRegex(ValueError, "unexpected staged member"):
            append(self.apk, self.jvm, self.exporters)


if __name__ == "__main__":
    unittest.main()
