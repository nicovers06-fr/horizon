package fr.nicovers06.horizonjdksmoke;

import android.app.Activity;
import android.os.Bundle;
import android.system.Os;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.Collections;
import java.util.Locale;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class JvmSmokeActivity extends Activity {
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private Button start;
    private TextView status;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.setGravity(Gravity.CENTER_VERTICAL);
        int p = (int) (24 * getResources().getDisplayMetrics().density);
        layout.setPadding(p, p, p, p);
        status = new TextView(this);
        status.setText("Diagnostic Java 25. Aucun compte, réseau ou fichier Minecraft.");
        status.setTextSize(18);
        status.setAccessibilityLiveRegion(TextView.ACCESSIBILITY_LIVE_REGION_POLITE);
        layout.addView(status);
        start = new Button(this);
        start.setText("Tester Java 25");
        start.setOnClickListener(v -> begin());
        layout.addView(start);
        setContentView(layout);
    }

    private void begin() {
        start.setEnabled(false);
        status.setText("Démarrage de Java 25…");
        worker.execute(() -> {
            String result;
            try {
                result = runTest();
            } catch (InterruptedException stopped) {
                Thread.currentThread().interrupt();
                return;
            } catch (Exception failure) {
                result = "Échec de préparation : " + failure.getClass().getSimpleName();
            }
            final String answer = result;
            runOnUiThread(() -> {
                if (isDestroyed() || isFinishing()) return;
                status.setText(answer);
                start.setEnabled(true);
            });
        });
    }

    private String runTest() throws Exception {
        Path scratch = Files.createTempDirectory(getCacheDir().toPath(), "jdk-");
        Path nativeDir = Paths.get(getApplicationInfo().nativeLibraryDir);
        Process child = null;
        try {
            for (String file : getAssets().list("runtime")) {
                copyAsset("runtime/" + file, scratch.resolve("lib").resolve(file));
            }
            for (String file : getAssets().list("security")) {
                copyAsset("security/" + file, scratch.resolve("lib/security").resolve(file));
            }
            copyAssetTree("conf", scratch.resolve("conf"));
            copyAsset("RuntimeSmoke.class", scratch.resolve("RuntimeSmoke.class"));
            Files.createDirectories(scratch.resolve("lib/server"));
            for (String name : getAssets().list("links")) {
                if (!name.matches("lib[a-z0-9_]+[.]so")) throw new IOException("Unexpected library name");
                Path installed = nativeDir.resolve(name);
                if (!Files.isRegularFile(installed)) throw new IOException("Missing installed library");
                Os.symlink(installed.toString(), scratch.resolve(
                        (name.equals("libjvm.so") ? "lib/server/" : "lib/") + name).toString());
            }
            Path log = scratch.resolve("console.log");
            ProcessBuilder pb = new ProcessBuilder(nativeDir.resolve("libhorizon_java.so").toString(),
                    "-Xshare:off", "-Xmx192m", "-Djava.awt.headless=true",
                    "-Djava.io.tmpdir=" + scratch, "-cp", scratch.toString(),
                    "RuntimeSmoke", scratch.toString());
            pb.directory(scratch.toFile()).redirectErrorStream(true).redirectOutput(log.toFile());
            pb.environment().keySet().removeAll(java.util.Arrays.asList(
                    "JDK_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "LD_PRELOAD", "CLASSPATH"));
            pb.environment().put("JAVA_HOME", scratch.toString());
            pb.environment().put("LD_LIBRARY_PATH", nativeDir.toString());
            child = pb.start();
            if (!child.waitFor(45, TimeUnit.SECONDS)) {
                return "Échec : Java n’a pas répondu en 45 secondes.";
            }
            byte[] data;
            try (var input = new java.io.RandomAccessFile(log.toFile(), "r")) {
                data = new byte[(int) Math.min(8192, input.length())];
                input.readFully(data);
            }
            String output = new String(data, java.nio.charset.StandardCharsets.UTF_8);
            if (child.exitValue() == 0 && output.contains("HORIZON_JAVA_25_ZIP_PNG_OK")) {
                return "OK : Java 25 a recréé l’image PNG depuis le ZIP.";
            }
            String lower = output.toLowerCase(Locale.ROOT);
            String step = lower.contains("cannot link executable") || lower.contains("dlopen failed")
                    ? "chargeur Android" : lower.contains("libjvm") && lower.contains("error")
                    ? "bibliothèque Java" : lower.contains("boot class path")
                    || lower.contains("modules") || lower.contains("java.home")
                    || lower.contains("java.security") ? "image Java"
                    : lower.contains("could not find") ? "classe de test" : "démarrage ou test Java";
            // The child runs only fixed, offline test inputs. Strip private installation
            // paths but keep the Bionic library and symbol names needed for diagnosis.
            String detail = output.replace(nativeDir.toString(), "<bibliothèques>")
                    .replace(scratch.toString(), "<cache>")
                    .replaceAll("/data/[^\\s\"')]+", "<dossier privé>").trim();
            if (detail.length() > 900) detail = detail.substring(0, 900) + "…";
            return "Échec : " + step + " (code " + child.exitValue() + ")."
                    + (detail.isEmpty() ? "" : "\n\n" + detail);
        } finally {
            if (child != null && child.isAlive()) {
                child.destroyForcibly();
                child.waitFor(5, TimeUnit.SECONDS);
            }
            try (var files = Files.walk(scratch)) {
                files.sorted(Collections.reverseOrder()).forEach(path -> {
                    try { Files.deleteIfExists(path); } catch (IOException ignored) {}
                });
            }
        }
    }

    private void copyAssetTree(String name, Path to) throws IOException {
        String[] entries = getAssets().list(name);
        if (entries.length == 0) {
            copyAsset(name, to);
        } else {
            for (String entry : entries) {
                copyAssetTree(name + "/" + entry, to.resolve(entry));
            }
        }
    }

    private void copyAsset(String name, Path to) throws IOException {
        Files.createDirectories(to.getParent());
        try (var input = getAssets().open(name)) {
            Files.copy(input, to, StandardCopyOption.REPLACE_EXISTING);
        }
    }

    @Override protected void onDestroy() {
        worker.shutdownNow();
        super.onDestroy();
    }
}
