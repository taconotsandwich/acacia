package com.acacia.audio.input;

import android.app.Activity;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public final class ProbeActivity extends Activity {
    static { System.loadLibrary("acacia_audio_android_input"); }
    private static native String runChecks(Activity activity);
    private TextView result;
    private Button run;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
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
            try { report = runChecks(this); }
            catch (Throwable error) { report = "FAIL " + error; }
            final String text = report;
            android.util.Log.i("AcaciaInputChecks", text);
            runOnUiThread(() -> { result.setText(text); run.setEnabled(true); });
        }, "audio-input-checks").start();
    }
}
