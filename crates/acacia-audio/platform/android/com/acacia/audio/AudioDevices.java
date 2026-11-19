package com.acacia.audio;

import android.content.Context;
import android.media.AudioDeviceCallback;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.os.Handler;
import android.os.Looper;

/** One callback registration for an independently owned native device watcher. */
public final class AudioDevices extends AudioDeviceCallback {
    private final AudioManager manager;
    private volatile long watcher;

    private static native void nativeChanged(long watcher);

    private AudioDevices(Context context, long watcher) {
        manager = (AudioManager) context.getApplicationContext().getSystemService(Context.AUDIO_SERVICE);
        if (manager == null) throw new IllegalStateException("AudioManager unavailable");
        this.watcher = watcher;
    }

    public static AudioDevices watch(Context context, long watcher) {
        AudioDevices owner = new AudioDevices(context, watcher);
        try {
            owner.manager.registerAudioDeviceCallback(owner, new Handler(Looper.getMainLooper()));
            return owner;
        } catch (RuntimeException error) {
            owner.close();
            throw error;
        }
    }

    public synchronized void close() {
        if (watcher == 0) return;
        watcher = 0;
        manager.unregisterAudioDeviceCallback(this);
    }

    private void changed() {
        long current = watcher;
        if (current != 0) nativeChanged(current);
    }

    @Override public void onAudioDevicesAdded(AudioDeviceInfo[] devices) { changed(); }
    @Override public void onAudioDevicesRemoved(AudioDeviceInfo[] devices) { changed(); }
}
