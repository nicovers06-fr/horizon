#!/usr/bin/env bash
# Exercises the same worker protocol and real child process lifecycle on Linux.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/cache" "$work/classes"
rustc --edition 2024 -D warnings "$here/worker.rs" -o "$work/worker"
cat > "$work/Host.java" <<'JAVA'
package fr.nicovers06.horizonexportprobe;
import java.io.File;
public final class Host {
    public static void main(String[] args) throws Exception {
        File cache = new File(args[1]);
        String text = WorkerProbe.run(new File(args[0]), cache, ProcessHandle.current().pid());
        if (!text.startsWith("OK") || cache.list().length != 0) throw new AssertionError(text);
        try {
            WorkerProbe.run(new File(args[0] + "-missing"), cache, ProcessHandle.current().pid());
            throw new AssertionError("a missing signed helper was not rejected");
        } catch (java.io.IOException expected) {
            if (cache.list().length != 0) throw new AssertionError("scratch not cleaned");
        }
        try {
            WorkerProbe.run(new File(args[0]), cache, 1);
            throw new AssertionError("incorrect parent identity was accepted");
        } catch (java.io.IOException expected) {
            if (cache.list().length != 0) throw new AssertionError("scratch not cleaned");
        }
        System.out.println(text);
    }
}
JAVA
javac --release 11 -d "$work/classes" "$here/WorkerProbe.java" "$work/Host.java"
java -cp "$work/classes" fr.nicovers06.horizonexportprobe.Host "$work/worker" "$work/cache"
