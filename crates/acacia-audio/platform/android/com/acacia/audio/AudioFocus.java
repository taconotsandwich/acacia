package com.acacia.audio;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.os.Handler;
import android.os.Looper;
import java.util.HashSet;

/** One process-wide focus request, shared by all native audio sessions. */
public final class AudioFocus {
    private static AudioFocus instance;
    private final AudioManager manager;
    private AudioFocusRequest request;
    private long revision;
    private final HashSet<Long> sessions = new HashSet<>();
    private boolean resumeOnGain;
    private int state = 3;

    private static native void nativeState(long session, int state);

    private AudioFocus(Context context) {
        manager = (AudioManager) context.getApplicationContext().getSystemService(Context.AUDIO_SERVICE);
        if (manager == null) throw new IllegalStateException("AudioManager unavailable");
    }

    public static synchronized AudioFocus acquire(Context context, long session) {
        boolean first = instance == null;
        if (first) instance = new AudioFocus(context);
        AudioFocus owner = instance;
        owner.sessions.add(session);
        try {
            if (first) owner.request();
            else nativeState(session, owner.state);
            return owner;
        } catch (RuntimeException error) {
            owner.release(session);
            throw error;
        }
    }

    public void resume() {
        synchronized (AudioFocus.class) {
            if (instance == this) request();
        }
    }

    public void release(long session) {
        synchronized (AudioFocus.class) {
            sessions.remove(session);
            if (sessions.isEmpty() && instance == this) {
                instance = null;
                resumeOnGain = false;
                ++revision;
                if (request != null) manager.abandonAudioFocusRequest(request);
            }
        }
    }

    private void request() {
        resumeOnGain = true;
        publish(3);
        try {
            long generation = ++revision;
            if (request != null) manager.abandonAudioFocusRequest(request);
            request = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                .setAcceptsDelayedFocusGain(true)
                .setWillPauseWhenDucked(true)
                .setOnAudioFocusChangeListener(change -> changed(generation, change),
                    new Handler(Looper.getMainLooper()))
                .build();
            int result = manager.requestAudioFocus(request);
            if (result == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) publish(0);
            else if (result == AudioManager.AUDIOFOCUS_REQUEST_DELAYED) publish(1);
            else { resumeOnGain = false; publish(4); }
        } catch (RuntimeException error) {
            resumeOnGain = false;
            publish(4);
            throw error;
        }
    }

    private void changed(long generation, int change) {
        synchronized (AudioFocus.class) {
            if (instance != this || generation != revision) return;
            switch (change) {
                case AudioManager.AUDIOFOCUS_GAIN:
                    if (resumeOnGain) publish(0);
                    break;
                case AudioManager.AUDIOFOCUS_LOSS:
                    resumeOnGain = false;
                    ++revision;
                    publish(2);
                    manager.abandonAudioFocusRequest(request);
                    break;
                case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK:
                    resumeOnGain = true;
                    publish(1);
                    break;
                default:
                    break;
            }
        }
    }

    private void publish(int value) {
        state = value;
        // A callback may release the last native owner of a session.
        for (long session : sessions.toArray(new Long[0])) nativeState(session, value);
    }
}
