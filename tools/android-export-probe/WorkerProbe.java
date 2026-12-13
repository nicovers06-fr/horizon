package fr.nicovers06.horizonexportprobe;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.TimeUnit;

/** Only the build-time fixed diagnostic jobs, no shell or commands from intents. */
final class WorkerProbe {
    private static final long LAUNCH_MS = 5_000;
    private static final long TIMEOUT_MS = 900;

    static String run(File binary, File cache, long callerPid)
            throws IOException, InterruptedException {
        final File scratch = java.nio.file.Files.createTempDirectory(cache.toPath(), "probe-").toFile();
        final File output = new File(scratch, "worker.log");
        try {
            int page = verify(runOne(binary, scratch, output, "probe", LAUNCH_MS), output, 0, callerPid);
            verify(runOne(binary, scratch, output, "fail", LAUNCH_MS), output, 19, callerPid);
            if (runOne(binary, scratch, output, "timeout", TIMEOUT_MS) != null) {
                throw new IOException("Le délai n’a pas interrompu le processus.");
            }
            int next = verify(runOne(binary, scratch, output, "probe", LAUNCH_MS), output, 0, callerPid);
            if (next != page) {
                throw new IOException("Taille de page incohérente entre les deux exécutions.");
            }
            return "OK — processus isolé, arrêt forcé et redémarrage (" + page / 1024 + " Kio).";
        } finally {
            output.delete();
            scratch.delete();
        }
    }

    private static Integer runOne(File binary, File cwd, File output, String command, long deadline)
            throws IOException, InterruptedException {
        final Process child = new ProcessBuilder(binary.getAbsolutePath(), command)
                .directory(cwd)
                .redirectErrorStream(true)
                .redirectOutput(output)
                .start();
        try {
            if (child.waitFor(deadline, TimeUnit.MILLISECONDS)) {
                return child.exitValue();
            }
            child.destroyForcibly();
            if (!child.waitFor(5, TimeUnit.SECONDS)) {
                throw new IOException("Le système n’a pas terminé le processus arrêté.");
            }
            return null;
        } finally {
            if (child.isAlive()) child.destroyForcibly();
        }
    }

    private static int verify(Integer exit, File output, int expected, long callerPid)
            throws IOException {
        if (exit == null || exit != expected) {
            throw new IOException("Le processus a renvoyé un résultat inattendu : " + exit);
        }
        try (FileInputStream in = new FileInputStream(output)) {
            ByteArrayOutputStream collected = new ByteArrayOutputStream();
            byte[] buf = new byte[128];
            int n;
            while ((n = in.read(buf)) >= 0) {
                if (collected.size() + n > 256) throw new IOException("Réponse trop longue.");
                collected.write(buf, 0, n);
            }
            String[] fields = new String(collected.toByteArray(), StandardCharsets.US_ASCII)
                    .trim().split(" ");
            if (fields.length == 4 && fields[0].equals("HORIZON_PROBE_V1")) {
                try {
                    long pid = Long.parseLong(fields[1]);
                    long parent = Long.parseLong(fields[2]);
                    int page = Integer.parseInt(fields[3]);
                    if (pid > 0 && pid != callerPid && parent == callerPid
                            && (page == 4096 || page == 16384 || page == 65536)) return page;
                } catch (NumberFormatException ignored) {
                    // Protocol validation below.
                }
            }
        }
        throw new IOException("Identité du processus ou taille de page non reconnue.");
    }
}
