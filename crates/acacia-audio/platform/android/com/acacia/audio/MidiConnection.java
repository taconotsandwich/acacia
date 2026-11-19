package com.acacia.audio;

import android.content.Context;
import android.media.midi.MidiDevice;
import android.media.midi.MidiDeviceInfo;
import android.media.midi.MidiInputPort;
import android.media.midi.MidiManager;
import android.media.midi.MidiOutputPort;
import android.media.midi.MidiReceiver;
import java.io.Closeable;
import java.io.IOException;
import java.util.ArrayList;

/** Owns one MIDI 1.0 connection, including asynchronous open and device removal. */
@SuppressWarnings("deprecation")
public final class MidiConnection implements Closeable {
    private final int portNumber;
    private final boolean input;
    private volatile long receiver;
    MidiDeviceOwner owner;
    private MidiOutputPort source;
    private MidiInputPort destination;
    private boolean closed;
    private String failure;

    private static native void nativeReceive(long receiver, byte[] bytes, int offset, int count, long nanos);

    private static MidiManager manager(Context context) {
        MidiManager manager = (MidiManager) context.getApplicationContext().getSystemService(Context.MIDI_SERVICE);
        if (manager == null) throw new IllegalStateException("Android MIDI service unavailable");
        return manager;
    }

    public static boolean supported(Context context) {
        return context.getApplicationContext().getSystemService(Context.MIDI_SERVICE) != null
            && context.getPackageManager().hasSystemFeature("android.software.midi");
    }

    public static String[] ports(Context context, boolean input) {
        ArrayList<String> result = new ArrayList<>();
        int type = input ? MidiDeviceInfo.PortInfo.TYPE_OUTPUT : MidiDeviceInfo.PortInfo.TYPE_INPUT;
        for (MidiDeviceInfo device : manager(context).getDevices()) {
            String name = device.getProperties().getString(MidiDeviceInfo.PROPERTY_NAME, "MIDI " + device.getId());
            for (MidiDeviceInfo.PortInfo port : device.getPorts()) {
                if (port.getType() != type) continue;
                result.add(device.getId() + ":" + port.getPortNumber());
                result.add(name + " / " + (port.getName().isEmpty() ? "Port " + port.getPortNumber() : port.getName()));
            }
        }
        return result.toArray(new String[0]);
    }

    private MidiConnection(int portNumber, boolean input, long receiver) {
        this.portNumber = portNumber;
        this.input = input;
        this.receiver = receiver;
    }

    public static MidiConnection open(Context context, int deviceId, int portNumber, boolean input, long receiver) {
        MidiManager manager = manager(context);
        MidiDeviceInfo selected = null;
        int type = input ? MidiDeviceInfo.PortInfo.TYPE_OUTPUT : MidiDeviceInfo.PortInfo.TYPE_INPUT;
        for (MidiDeviceInfo device : manager.getDevices()) {
            if (device.getId() != deviceId) continue;
            for (MidiDeviceInfo.PortInfo port : device.getPorts()) {
                if (port.getType() == type && port.getPortNumber() == portNumber) selected = device;
            }
        }
        if (selected == null) throw new IllegalArgumentException("MIDI port no longer available");
        MidiConnection connection = new MidiConnection(portNumber, input, receiver);
        MidiDeviceOwner.acquire(manager, selected, connection);
        return connection;
    }

    // Called with MidiDeviceOwner.LOCK held after the shared device has opened.
    void opened(MidiDevice value) {
        if (closed) return;
        try {
            if (input) {
                source = value.openOutputPort(portNumber);
                if (source == null) throw new IOException("MIDI input port unavailable");
                source.connect(new MidiReceiver() {
                    @Override public void onSend(byte[] bytes, int offset, int count, long nanos) throws IOException {
                        long current = receiver;
                        if (current == 0) return;
                        try { nativeReceive(current, bytes, offset, count, nanos); }
                        catch (RuntimeException error) {
                            fail("MIDI receive failed: " + error);
                            throw new IOException(error);
                        }
                    }
                });
            } else {
                destination = value.openInputPort(portNumber);
                if (destination == null) throw new IOException("MIDI output port unavailable or already in use");
            }
        } catch (IOException | RuntimeException error) { fail(error.toString()); }
    }

    public boolean ready() {
        synchronized (MidiDeviceOwner.LOCK) {
            if (failure != null) throw new IllegalStateException(failure);
            if (closed) throw new IllegalStateException("MIDI connection closed");
            return input ? source != null : destination != null;
        }
    }

    public void send(byte[] bytes) throws IOException {
        MidiInputPort port;
        synchronized (MidiDeviceOwner.LOCK) {
            if (!ready() || input) throw new IllegalStateException("MIDI output not ready");
            port = destination;
        }
        try { port.send(bytes, 0, bytes.length); }
        catch (IOException | RuntimeException error) { fail(error.toString()); throw error; }
    }

    void fail(String error) {
        synchronized (MidiDeviceOwner.LOCK) {
            if (failure == null) failure = error;
            close();
        }
    }

    static void release(Closeable value) {
        if (value == null) return;
        try { value.close(); } catch (IOException ignored) { }
    }

    @Override public void close() {
        synchronized (MidiDeviceOwner.LOCK) {
            if (closed) return;
            closed = true;
            receiver = 0;
            release(source); source = null;
            release(destination); destination = null;
            if (owner != null) { owner.release(this); owner = null; }
        }
    }
}
