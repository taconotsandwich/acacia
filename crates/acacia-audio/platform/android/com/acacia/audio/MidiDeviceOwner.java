package com.acacia.audio;

import android.media.midi.MidiDevice;
import android.media.midi.MidiDeviceInfo;
import android.media.midi.MidiManager;
import android.os.Handler;
import android.os.Looper;
import java.util.ArrayList;
import java.util.HashMap;

/** One Android open per device, with independent port owners. */
@SuppressWarnings("deprecation")
final class MidiDeviceOwner extends MidiManager.DeviceCallback {
    static final Object LOCK = new Object();
    private static final HashMap<Integer, MidiDeviceOwner> DEVICES = new HashMap<>();
    private final MidiManager manager;
    private final int id;
    private final ArrayList<MidiConnection> connections = new ArrayList<>();
    private MidiDevice device;
    private boolean opening = true;
    private boolean registered;
    private boolean failed;

    private MidiDeviceOwner(MidiManager manager, int id) { this.manager = manager; this.id = id; }

    static void acquire(MidiManager manager, MidiDeviceInfo info, MidiConnection connection) {
        synchronized (LOCK) {
            MidiDeviceOwner owner = DEVICES.get(info.getId());
            boolean start = owner == null;
            if (start) { owner = new MidiDeviceOwner(manager, info.getId()); DEVICES.put(info.getId(), owner); }
            owner.connections.add(connection);
            connection.owner = owner;
            if (owner.device != null) connection.opened(owner.device);
            if (!start) return;
            try {
                Handler handler = new Handler(Looper.getMainLooper());
                manager.registerDeviceCallback(owner, handler);
                owner.registered = true;
                manager.openDevice(info, owner::opened, handler);
            } catch (RuntimeException error) {
                owner.fail(error.toString());
                throw error;
            }
        }
    }

    private void opened(MidiDevice value) {
        synchronized (LOCK) {
            opening = false;
            if (failed || connections.isEmpty()) {
                MidiConnection.release(value);
                dispose();
                return;
            }
            if (value == null) { fail("MIDI device open failed"); return; }
            device = value;
            for (MidiConnection connection : new ArrayList<>(connections)) connection.opened(value);
        }
    }

    // Keep a pending open in DEVICES until its callback arrives. A new owner
    // can join it instead of racing Android's in-progress service binding.
    void release(MidiConnection connection) {
        connections.remove(connection);
        if (connections.isEmpty() && (!opening || failed)) dispose();
    }

    private void fail(String error) {
        failed = true;
        for (MidiConnection connection : new ArrayList<>(connections)) connection.fail(error);
        dispose();
    }

    private void dispose() {
        if (DEVICES.get(id) == this) DEVICES.remove(id);
        try {
            if (registered) { registered = false; manager.unregisterDeviceCallback(this); }
        } finally {
            MidiConnection.release(device);
            device = null;
        }
    }

    @Override public void onDeviceRemoved(MidiDeviceInfo info) {
        synchronized (LOCK) { if (info.getId() == id) fail("MIDI device disconnected"); }
    }
}
