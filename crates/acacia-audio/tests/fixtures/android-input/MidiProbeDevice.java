package com.acacia.audio.input;

import android.content.Context;
import android.content.ComponentName;
import android.content.pm.PackageManager;
import android.media.midi.MidiDeviceService;
import android.media.midi.MidiDeviceStatus;
import android.media.midi.MidiReceiver;
import android.os.Handler;
import android.os.Looper;
import java.io.IOException;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

public final class MidiProbeDevice extends MidiDeviceService {
    private static volatile boolean inputOpen;
    private static volatile int outputCount;
    private static CountDownLatch release;

    private final MidiReceiver receiver = new MidiReceiver() {
        @Override public void onSend(byte[] bytes, int offset, int count, long timestamp) throws IOException {
            getOutputPortReceivers()[0].send(bytes, offset, count, timestamp == 0 ? System.nanoTime() : timestamp);
        }
    };

    @Override public MidiReceiver[] onGetInputPortReceivers() { return new MidiReceiver[] { receiver }; }

    @Override public void onDeviceStatusChanged(MidiDeviceStatus status) {
        inputOpen = status.isInputPortOpen(0);
        outputCount = status.getOutputPortOpenCount(0);
    }

    @Override public void onDestroy() {
        inputOpen = false;
        outputCount = 0;
        super.onDestroy();
    }

    public static int openPorts() { return outputCount + (inputOpen ? 1 : 0); }

    public static int deviceOwners() throws ReflectiveOperationException {
        Class<?> type = Class.forName("com.acacia.audio.MidiDeviceOwner");
        java.lang.reflect.Field lock = type.getDeclaredField("LOCK");
        java.lang.reflect.Field devices = type.getDeclaredField("DEVICES");
        lock.setAccessible(true); devices.setAccessible(true);
        synchronized (lock.get(null)) { return ((java.util.Map<?, ?>) devices.get(null)).size(); }
    }

    public static void enabled(Context context, boolean enabled) {
        context.getPackageManager().setComponentEnabledSetting(new ComponentName(context, MidiProbeDevice.class),
            enabled ? PackageManager.COMPONENT_ENABLED_STATE_ENABLED : PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
            PackageManager.DONT_KILL_APP);
    }

    // Hold the platform's delivery thread so a Rust owner closes before its
    // pending Android open callback runs. The timeout prevents a wedged UI.
    public static void holdCallbacks(boolean hold) throws InterruptedException {
        if (!hold) { if (release != null) release.countDown(); release = null; return; }
        CountDownLatch entered = new CountDownLatch(1);
        CountDownLatch finish = new CountDownLatch(1);
        release = finish;
        new Handler(Looper.getMainLooper()).post(() -> {
            entered.countDown();
            try { finish.await(3, TimeUnit.SECONDS); }
            catch (InterruptedException error) { Thread.currentThread().interrupt(); }
        });
        if (!entered.await(3, TimeUnit.SECONDS)) throw new IllegalStateException("Main thread did not enter MIDI callback gate");
    }
}
