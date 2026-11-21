package com.acacia.audio.input;

import android.app.Activity;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.media.AudioManager;
import android.media.AudioFocusRequest;
import java.lang.reflect.Field;
import java.lang.reflect.Method;

public final class ProbeActivity extends Activity {
    static { System.loadLibrary("acacia_audio_android_input"); }
    private static native String runChecks(Activity activity, int mode);
    private TextView result;
    private Button run;
    private static AudioManager.OnAudioFocusChangeListener previousFocus;
    private static AudioManager testManager;
    private static AudioFocusRequest competitor;

    private static void competeForFocus(boolean acquire) {
        if (acquire) {
            competitor = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                .setOnAudioFocusChangeListener(change -> {})
                .build();
            if (testManager.requestAudioFocus(competitor) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw new IllegalStateException("Competing focus request denied");
        } else if (competitor != null) {
            testManager.abandonAudioFocusRequest(competitor);
            competitor = null;
        }
    }

    private static Object focusOwner() throws ReflectiveOperationException {
        Field field = com.acacia.audio.AudioFocus.class.getDeclaredField("instance");
        field.setAccessible(true);
        return field.get(null);
    }

    // Exercise the platform callback handler, including delivery from a
    // retired request. These are injected transitions, not physical calls.
    private static void changeFocus(int change, boolean previous) throws ReflectiveOperationException {
        AudioManager.OnAudioFocusChangeListener listener = previousFocus;
        if (!previous) {
            Object owner = focusOwner();
            if (owner == null) throw new IllegalStateException("No focus owner");
            Field field = com.acacia.audio.AudioFocus.class.getDeclaredField("revision");
            field.setAccessible(true);
            long revision = field.getLong(owner);
            Method changed = com.acacia.audio.AudioFocus.class.getDeclaredMethod("changed", long.class, int.class);
            changed.setAccessible(true);
            listener = value -> {
                try { changed.invoke(owner, revision, value); }
                catch (ReflectiveOperationException error) { throw new IllegalStateException(error); }
            };
            previousFocus = listener;
        }
        if (listener == null) throw new IllegalStateException("No focus listener");
        listener.onAudioFocusChange(change);
    }

    private static void requireFocusReleased() throws ReflectiveOperationException {
        if (focusOwner() != null) throw new IllegalStateException("Focus owner leaked");
        if (previousFocus != null) previousFocus.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN);
        previousFocus = null;
    }

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        testManager = (AudioManager) getSystemService(AUDIO_SERVICE);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.setPadding(32, 80, 32, 32);
        run = new Button(this);
        run.setText("Run capture checks");
        result = new TextView(this);
        result.setText("Ready");
        layout.addView(run);
        layout.addView(result);
        setContentView(layout);
        run.setOnClickListener(view -> {
            if (checkSelfPermission("android.permission.RECORD_AUDIO") != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[] { "android.permission.RECORD_AUDIO" }, 1);
            } else {
                check();
            }
        });
        if (getIntent().getBooleanExtra("device_checks", false)
                || getIntent().getBooleanExtra("defaults_checks", false)
                || getIntent().getBooleanExtra("midi_checks", false)
                || getIntent().getBooleanExtra("capture_checks", false)
                || getIntent().getBooleanExtra("benchmark_checks", false)) run.post(this::check);
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) check();
        else result.setText("Microphone permission refused");
    }

    private void check() {
        run.setEnabled(false);
        result.setText("Running capture checks");
        new Thread(() -> {
            String report;
            try {
                int mode = getIntent().getBooleanExtra("benchmark_checks", false) ? 4
                    : getIntent().getBooleanExtra("device_checks", false) ? 1
                    : getIntent().getBooleanExtra("defaults_checks", false) ? 2
                    : getIntent().getBooleanExtra("midi_checks", false) ? 3 : 0;
                report = runChecks(this, mode);
            }
            catch (Throwable error) { report = "FAIL " + error; }
            final String text = report;
            String token = getIntent().getStringExtra("acacia_bench_run");
            String logged = token == null ? text
                : "ACACIA_BENCH_RUN " + token + " "
                    + text.replace("\n", "\nACACIA_BENCH_RUN " + token + " ");
            android.util.Log.i("AcaciaInputChecks", logged);
            runOnUiThread(() -> { result.setText(text); run.setEnabled(true); });
        }, "audio-input-checks").start();
    }
}
