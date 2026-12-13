#!/usr/bin/env python3
"""Apply a fixed Android OpenJDK patch against the pinned GA tag, or fail."""
from pathlib import Path
import hashlib
import re
import subprocess
import sys
import tempfile

JDK_SOURCE = "fda231468e56663992785ec199a6efb8eca3cc7a"
FCL_PATCH_SHA256 = "c9aa3e953f9abcf1f4b3b3ac2af92d1a33fca9349d5cca6c38c4b75db450119b"
REBASE = {
    "make/autoconf/libraries.m4": (
        'm4_include([lib-tests.m4])',
        '     test "x$OPENJDK_TARGET_OS" = xmacosx ||\n'
        '     test "x$ENABLE_HEADLESS_ONLY" = xtrue; then\n',
        '     test "x$OPENJDK_TARGET_OS" = xmacosx ||\n'
        '     test "x$OPENJDK_TARGET_OS" = xandroid ||\n'
        '     test "x$ENABLE_HEADLESS_ONLY" = xtrue; then\n',
    ),
    "src/hotspot/os/linux/os_linux.cpp": (
        '+     #define SYS_gettid 178\n',
        '    #define SYS_gettid 186\n  #else',
        '    #define SYS_gettid 186\n  #elif defined(__aarch64__)\n'
        '    #define SYS_gettid 178\n  #else',
    ),
}


def rebased_parts(patch):
    omitted = set()
    parts = []
    for section in re.split(r"(?=^diff --git a/)", patch, flags=re.MULTILINE):
        first = section.splitlines()[0] if section else ""
        name = first.removeprefix("diff --git a/").partition(" b/")[0]
        if name not in REBASE:
            parts.append(section)
            continue
        header, *hunks = re.split(r"(?=^@@ )", section, flags=re.MULTILINE)
        marker = REBASE[name][0]
        keep = []
        for hunk in hunks:
            if marker in hunk:
                if name in omitted:
                    raise ValueError(f"duplicate known conflicting hunk: {name}")
                omitted.add(name)
            else:
                keep.append(hunk)
        if keep:
            parts.extend([header, *keep])
    if set(REBASE) != omitted:
        raise ValueError(f"unexpected Android patch shape: {omitted}")
    return "".join(parts)


def prepare(root, original):
    def git(*args):
        return subprocess.check_output(["git", "-C", str(root), *args], text=True).strip()

    if git("rev-parse", "HEAD") != JDK_SOURCE or git("status", "--porcelain"):
        raise ValueError("use a clean checkout at the pinned OpenJDK GA commit")
    raw = original.read_bytes()
    if hashlib.sha256(raw).hexdigest() != FCL_PATCH_SHA256:
        raise ValueError("Android patch differs from its pinned digest")
    for name, (_, before, _) in REBASE.items():
        if (root / name).read_text().count(before) != 1:
            raise ValueError(f"unexpected OpenJDK source in {name}")
    with tempfile.TemporaryDirectory() as work:
        patch = Path(work) / "checked.diff"
        patch.write_text(rebased_parts(raw.decode("utf-8")))
        git("apply", "--check", str(patch))
        git("apply", str(patch))
    for name, (_, before, after) in REBASE.items():
        path = root / name
        source = path.read_text()
        if source.count(before) != 1:
            raise ValueError(f"unexpected rebased source in {name}")
        path.write_text(source.replace(before, after, 1))
    # Bionic provides dlvsym from API 24. Keep the compatibility shim only
    # for older Android targets and musl, where the symbol is unavailable.
    path = root / "src/hotspot/os/linux/os_linux.cpp"
    source = path.read_text()
    guard = "#if defined(MUSL_LIBC) || defined(__ANDROID__)\n// dlvsym is not a part of POSIX"
    if source.count(guard) != 1:
        raise ValueError("unexpected Android dlvsym shim")
    path.write_text(source.replace(
        guard,
        "#if defined(MUSL_LIBC) || (defined(__ANDROID__) && __ANDROID_API__ < 24)\n"
        "// dlvsym is not a part of POSIX",
        1,
    ))
    git("diff", "--check")
    print(f"Applied pinned Android port to {JDK_SOURCE}; rebased two known hunks and selected the API-level dlvsym shim.")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: prepare-openjdk-source.py CLEAN_OPENJDK_CHECKOUT PINNED_FCL_PATCH")
    try:
        prepare(Path(sys.argv[1]), Path(sys.argv[2]))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"OpenJDK source prep failed: {error}")
