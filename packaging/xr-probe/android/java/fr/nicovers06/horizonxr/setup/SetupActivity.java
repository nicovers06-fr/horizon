package fr.nicovers06.horizonxr.setup;

import android.app.AlertDialog;
import android.app.Dialog;
import android.app.NativeActivity;
import android.content.ContentValues;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Log;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicInteger;

/** First-run UI only; the Rust host owns the world and the setup worker. */
public class SetupActivity extends NativeActivity {
    /** Explicit second entry point, after the launcher has validated the local world. */
    public static final class Immersive extends SetupActivity {}

    private final AtomicInteger choice = new AtomicInteger();
    private Dialog setupDialog;
    private Uri startupReport;
    private TextView status;
    private Button start;
    private Button cancel;
    private ProgressBar progress;
    private boolean running;
    // Set by the native thread after the flat renderer and server have shut down.
    private volatile boolean flatSoloFinished;
    private final boolean french = "fr".equals(Locale.getDefault().getLanguage());

    @Override
    protected void onCreate(Bundle state) {
        beginStartupReport();
        markStartup("H0 Android activity: before native load");
        try {
            super.onCreate(state);
        } catch (RuntimeException | LinkageError failure) {
            // Fixed error class only: never copy credentials, paths or an exception dump.
            markStartup(failure instanceof LinkageError
                    ? "H0L Android failed to load the native engine"
                    : "H0A Android failed to create the native activity");
            throw failure;
        }
        markStartup("H1 Android activity: native load returned");
    }

    private void beginStartupReport() {
        try {
            ContentValues values = new ContentValues();
            values.put(MediaStore.MediaColumns.DISPLAY_NAME,
                    "Horizon-Solo-demarrage-" + System.currentTimeMillis() + ".txt");
            values.put(MediaStore.MediaColumns.MIME_TYPE, "text/plain");
            values.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS);
            startupReport = getContentResolver().insert(
                    MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
        } catch (RuntimeException unavailable) {
            Log.w("HorizonXR", "Could not create the local startup report");
        }
    }

    private void markStartup(String code) {
        Uri report = startupReport;
        if (report == null) return;
        try (OutputStream out = getContentResolver().openOutputStream(report, "wa")) {
            if (out != null) out.write((code + "\n").getBytes(StandardCharsets.US_ASCII));
        } catch (IOException | RuntimeException unavailable) {
            startupReport = null;
            Log.w("HorizonXR", "Could not write the local startup report");
        }
    }

    public void horizonShowSetup() {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || setupDialog != null) return;
            markStartup("H2 setup requested by native engine");
            // NativeActivity takes its own window's surface and input queue.
            // Use an ordinary separate window so Android can draw and route taps
            // before the Rust renderer has a frame to show.
            Dialog dialog = new Dialog(this, android.R.style.Theme_Material_NoActionBar_Fullscreen);
            dialog.setCancelable(false);
            FrameLayout overlay = new FrameLayout(dialog.getContext());
            overlay.setBackgroundColor(Color.rgb(17, 25, 30));
            overlay.setClickable(true);
            ScrollView scroll = new ScrollView(this);
            FrameLayout.LayoutParams scrollParams = new FrameLayout.LayoutParams(
                    Math.min(getResources().getDisplayMetrics().widthPixels, dp(650)),
                    ViewGroup.LayoutParams.MATCH_PARENT, Gravity.CENTER);
            overlay.addView(scroll, scrollParams);

            LinearLayout content = new LinearLayout(this);
            content.setOrientation(LinearLayout.VERTICAL);
            content.setPadding(dp(26), dp(18), dp(26), dp(18));
            scroll.addView(content);
            content.addView(text("Horizon Solo", 28));
            content.addView(text(french
                    ? "Prépare le jeu sur cet appareil. Si tu as le droit d’utiliser les données de Minecraft Java 26.3, tu peux les récupérer depuis la source officielle. La préparation se fait ici, sans PC. Le pack de textures sélectionné est Relief."
                    : "Set up the game on this device. If you have the right to use the Minecraft Java 26.3 data, you can get it from the official source. Setup runs here, without a PC. Relief is the selected texture pack.", 16));
            content.addView(text(french
                    ? "Tu as déjà un ZIP Horizon préparé ? Ouvre-le avec Horizon depuis l’application Fichiers. Une sauvegarde existante ne sera jamais remplacée."
                    : "Already have a prepared Horizon ZIP? Open it with Horizon from the Files app. Existing saves are never replaced.", 14));
            status = text("", 15);
            status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
            content.addView(status);
            progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
            progress.setMax(100);
            progress.setProgressTintList(ColorStateList.valueOf(0xff9ed7a7));
            progress.setVisibility(View.GONE);
            content.addView(progress);

            LinearLayout actions = new LinearLayout(this);
            actions.setOrientation(LinearLayout.VERTICAL);
            content.addView(actions);
            start = new Button(this);
            start.setText(french ? "Télécharger et préparer" : "Download and set up");
            start.setOnClickListener(v -> {
                if (running) return;
                running = true;
                markStartup("H4 player requested first-run preparation");
                showState(1, -1);
                choice.set(1);
            });
            actions.addView(start);
            cancel = new Button(this);
            cancel.setText(french ? "Quitter" : "Exit");
            cancel.setOnClickListener(v -> {
                cancel.setEnabled(false);
                if (running) {
                    status.setText(french ? "Annulation en cours…" : "Cancelling…");
                    choice.set(-1);
                } else {
                    choice.set(-2);
                }
            });
            actions.addView(cancel);
            dialog.setContentView(overlay);
            setupDialog = dialog;
            dialog.show();
            markStartup("H3 setup window shown");
            Window window = dialog.getWindow();
            if (window != null) {
                window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
            }
            start.requestFocus();
        });
    }

    /** Consume one UI event; reading this method never grants download consent. */
    public int horizonSetupChoice() {
        return choice.getAndSet(0);
    }

    public void horizonSetupState(int state, int percent) {
        runOnUiThread(() -> {
            if (!isFinishing() && setupDialog != null) showState(state, percent);
        });
    }

    public void horizonHideSetup() {
        runOnUiThread(() -> {
            markStartup("H5 setup completed; switching to renderer");
            closeSetupDialog();
        });
    }

    /** Returns true only for the panel entry point, never the VR activity. */
    public boolean horizonOfferImmersive() {
        if (this instanceof Immersive) return false;
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) return;
            closeSetupDialog();
            markStartup("H6 headset panel ready");
            AlertDialog dialog = new AlertDialog.Builder(this)
                    .setTitle("Horizon Solo")
                    .setMessage(french ? "Le jeu est prêt. Lance le mode VR."
                            : "The game is ready. Start VR.")
                    .setPositiveButton(french ? "Entrer en VR" : "Enter VR", null)
                    .setNegativeButton(french ? "Quitter" : "Exit", (d, w) -> finish())
                    .setOnCancelListener(d -> finish())
                    .create();
            setupDialog = dialog;
            dialog.show();
            Button enter = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
            enter.setOnClickListener(v -> {
                enter.setEnabled(false);
                try {
                    Intent intent = new Intent(this, Immersive.class)
                            .setAction(Intent.ACTION_MAIN)
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    startActivity(intent);
                    markStartup("H7 immersive activity requested");
                    finishAndRemoveTask();
                } catch (RuntimeException unavailable) {
                    markStartup("H7F immersive activity unavailable");
                    dialog.setMessage(french ? "Impossible d’ouvrir le mode VR. Réessaie."
                            : "Could not open VR. Try again.");
                    enter.setEnabled(true);
                }
            });
        });
        return true;
    }

    /** Solo's native process-wide registries cannot be initialized a second time. */
    public void horizonCloseFlatSolo() {
        if (this instanceof Immersive) return;
        flatSoloFinished = true;
        runOnUiThread(() -> {
            if (!isFinishing() && !isDestroyed()) finish();
        });
    }

    @Override
    protected void onDestroy() {
        closeSetupDialog();
        super.onDestroy();
        // NativeActivity has returned from native teardown. Post to let the
        // current Android lifecycle transaction finish before recycling.
        if (flatSoloFinished) {
            new android.os.Handler(getMainLooper()).post(() ->
                    android.os.Process.killProcess(android.os.Process.myPid()));
        }
    }

    private void closeSetupDialog() {
        Dialog dialog = setupDialog;
        setupDialog = null;
        if (dialog != null) dialog.dismiss();
    }

    private void showState(int state, int percent) {
        running = state >= 1 && state <= 4;
        start.setEnabled(!running);
        cancel.setEnabled(true);
        cancel.setText(running ? (french ? "Annuler" : "Cancel") : (french ? "Quitter" : "Exit"));
        progress.setVisibility(running ? View.VISIBLE : View.GONE);
        progress.setIndeterminate(percent < 0);
        if (running && percent >= 0) progress.setProgress(percent);
        switch (state) {
            case 1: status.setText(french ? "Préparation de l’application…" : "Preparing the app…"); break;
            case 2: status.setText(french ? "Téléchargement des données vérifiées…" : "Downloading verified data…"); break;
            case 3: status.setText(french ? "Préparation du jeu sur cet appareil…" : "Preparing the game on this device…"); break;
            case 4: status.setText(french ? "Vérification avant démarrage…" : "Checking before launch…"); break;
            case 5: status.setText(french ? "Préparation annulée. Aucun monde n’a été remplacé."
                    : "Setup cancelled. No world was replaced."); break;
            default: showFailure(percent); break;
        }
    }

    private void showFailure(int phase) {
        final String detail;
        switch (phase) {
            case 1: detail = french ? "lecture du kit embarqué" : "reading the bundled setup kit"; break;
            case 2: detail = french ? "récupération des données vérifiées" : "acquiring verified data"; break;
            case 3: detail = french ? "préparation locale du jeu" : "preparing the game on this device"; break;
            case 4: detail = french ? "vérification du monde" : "validating the world"; break;
            default: phase = 0; detail = french ? "étape inconnue" : "unknown stage"; break;
        }
        String code = "FR0" + phase;
        markStartup(code + " first-run preparation stopped");
        status.setText((french ? "La préparation s’est arrêtée : " : "Setup stopped: ")
                + detail + " (" + code + ")");
    }

    private TextView text(String value, int size) {
        TextView view = new TextView(this);
        view.setText(value);
        view.setTextSize(size);
        view.setTextColor(Color.WHITE);
        view.setPadding(0, 0, 0, dp(10));
        return view;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
