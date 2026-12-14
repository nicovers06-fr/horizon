#!/usr/bin/env python3
from pathlib import Path
import os
import runpy
import subprocess
import tempfile
import unittest
import zipfile
import xml.etree.ElementTree as ET

append = runpy.run_path(str(Path(__file__).with_name("append-first-run-payload.py")))["append"]

envelope = runpy.run_path(str(Path(__file__).with_name("verify-first-run-apk.py")))
verify = envelope["verify"]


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

    def test_envelope_accepts_aapt2_resource_table_without_accepting_unlisted_assets(self):
        aapt2 = os.environ.get("TEST_AAPT2")
        if aapt2:
            manifest = Path(__file__).with_name("AndroidManifest.xml")
            subprocess.run(
                [aapt2, "link", "-I", os.environ["TEST_ANDROID_PLATFORM"],
                 "--manifest", str(manifest), "-o", str(self.apk)], check=True,
            )
        else:
            with zipfile.ZipFile(self.apk, "a") as apk:
                apk.writestr("resources.arsc", b"fixture")
        append(self.apk, self.jvm, self.exporters)
        with zipfile.ZipFile(self.apk, "a") as apk:
            self.assertIn("resources.arsc", apk.namelist())
            for name in ("classes.dex", "lib/arm64-v8a/libhorizon_xr_probe.so",
                         "lib/arm64-v8a/libopenxr_loader.so", "assets/licenses/OpenXR-Loader-LICENSE.txt"):
                apk.writestr(name, b"fixture")
        verify(self.apk)
        with zipfile.ZipFile(self.apk, "a") as apk:
            apk.writestr("assets/foreign.jar", b"fixture")
        with self.assertRaisesRegex(ValueError, "unexpected APK member: assets/foreign.jar"):
            verify(self.apk)

    def test_first_run_has_separate_panel_and_immersive_routes(self):
        manifest = self.root / "AndroidManifest.xml"
        source = Path(__file__).with_name(manifest.name).read_text()
        manifest.write_text(source.replace(
            "android.app.NativeActivity", "fr.nicovers06.horizonxr.setup.SetupActivity"
        ))
        script = runpy.run_path(str(Path(__file__).with_name("split-first-run-manifest.py")))
        script["split"](manifest)
        a = script["a"]
        launcher = "android.intent.category.LAUNCHER"
        hmd = "org.khronos.openxr.intent.category.IMMERSIVE_HMD"
        panel, vr = ET.parse(manifest).findall("./application/activity")
        self.assertEqual(panel.attrib[a("exported")], "true")
        self.assertEqual(vr.attrib[a("exported")], "false")
        self.assertTrue(vr.attrib[a("name")].endswith("$Immersive"))
        self.assertIn(a("taskAffinity"), vr.attrib)
        categories = lambda node: {child.attrib[a("name")] for child in node.findall(".//category")}
        self.assertEqual(categories(panel), {launcher, "com.oculus.intent.category.2D"})
        self.assertEqual(categories(vr), {hmd, "com.oculus.intent.category.VR",
                                          "android.intent.category.DEFAULT"})
        aapt2 = os.environ.get("TEST_AAPT2")
        if aapt2:
            subprocess.run(
                [aapt2, "link", "-I", os.environ["TEST_ANDROID_PLATFORM"],
                 "--manifest", str(manifest), "-o", str(self.apk)], check=True,
            )
            data = subprocess.check_output([aapt2, "dump", "badging", str(self.apk)], text=True)
            entries = [line for line in data.splitlines() if line.startswith("launchable-activity:")]
            self.assertEqual(len(entries), 1)
            self.assertIn("name='fr.nicovers06.horizonxr.setup.SetupActivity'", entries[0])

    def test_large_modules_need_the_exact_runtime_path(self):
        actual_image_size = 150_232_464
        limit = envelope["file_limit"]
        self.assertLessEqual(actual_image_size, limit("jvm/runtime/modules"))
        self.assertGreater(actual_image_size, limit("jvm/runtime/jvm.cfg"))
        self.assertGreater(actual_image_size, limit("jvm/openjdk-legal/modules"))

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
