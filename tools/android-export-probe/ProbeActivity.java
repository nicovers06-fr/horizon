package fr.nicovers06.horizonexportprobe;

import android.app.Activity;
import android.os.Bundle;
import android.os.Process;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.File;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class ProbeActivity extends Activity {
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
        TextView title = new TextView(this);
        title.setText("Diagnostic Horizon");
        title.setTextSize(28);
        layout.addView(title);
        status = new TextView(this);
        status.setText("Test du préparateur Android. Aucun fichier du jeu et aucune connexion.");
        status.setTextSize(18);
        status.setPadding(0,p,0,p);
        status.setAccessibilityLiveRegion(TextView.ACCESSIBILITY_LIVE_REGION_POLITE);
        layout.addView(status);
        start = new Button(this);
        start.setText("Lancer le diagnostic");
        start.setOnClickListener(v -> run());
        layout.addView(start);
        setContentView(layout);
    }

    private void run() {
        start.setEnabled(false);
        status.setText("Diagnostic en cours…");
        final File helper = new File(getApplicationInfo().nativeLibraryDir, "libhorizon_worker_probe.so");
        final File cache = getCacheDir();
        worker.execute(() -> {
            String result;
            try {
                result = WorkerProbe.run(helper, cache, Process.myPid());
            } catch (InterruptedException stopped) {
                Thread.currentThread().interrupt();
                return;
            } catch (Exception failure) {
                String message = failure.getMessage();
                // Native startup failures may contain installation-directory details.
                if (message == null || message.contains(helper.getAbsolutePath())) {
                    message = "Lancement du processus natif refusé ou incompatible.";
                }
                result = "Échec — " + message;
            }
            final String answer = result;
            runOnUiThread(() -> {
                if (isDestroyed() || isFinishing()) return;
                status.setText(answer);
                start.setEnabled(true);
            });
        });
    }

    @Override protected void onDestroy() {
        worker.shutdownNow();
        super.onDestroy();
    }
}
