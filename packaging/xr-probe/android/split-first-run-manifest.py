#!/usr/bin/env python3
"""Separate the first-run panel from the owned OpenXR activity."""
import copy
import sys
import xml.etree.ElementTree as ET

ANDROID = "http://schemas.android.com/apk/res/android"
META = "http://schemas.meta.com/metavr-sdk"
ET.register_namespace("android", ANDROID)
ET.register_namespace("metavr", META)


def a(name):
    return f"{{{ANDROID}}}{name}"


def split(path):
    tree = ET.parse(path)
    root = tree.getroot()
    app = root.find("application")
    panel = app.find("activity")
    name = panel.attrib[a("name")]
    assert name == "fr.nicovers06.horizonxr.setup.SetupActivity"
    vr = copy.deepcopy(panel)
    vr.set(a("name"), name + "$Immersive")
    vr.set(a("exported"), "false")
    vr.set(a("taskAffinity"), root.attrib["package"] + ".immersive")
    vr.set(a("launchMode"), "singleTask")
    main = vr.find("intent-filter")
    for node in list(vr.findall("intent-filter"))[1:]:
        vr.remove(node)
    panel_main = panel.find("intent-filter")
    for category in list(panel_main.findall("category")):
        if category.attrib[a("name")] != "android.intent.category.LAUNCHER":
            panel_main.remove(category)
    for category in list(main.findall("category")):
        if category.attrib[a("name")] == "android.intent.category.LAUNCHER":
            main.remove(category)
    ET.SubElement(panel_main, "category", {a("name"): "com.oculus.intent.category.2D"})
    ET.SubElement(main, "category", {a("name"): "android.intent.category.DEFAULT"})
    panel.set(a("resizeableActivity"), "true")
    app.append(vr)
    ET.SubElement(root, f"{{{META}}}uses-metavr-sdk",
                  {f"{{{META}}}minSdkVersion": "69", f"{{{META}}}targetSdkVersion": "207"})
    tree.write(path, encoding="utf-8", xml_declaration=True)


if __name__ == "__main__":
    split(sys.argv[1])
