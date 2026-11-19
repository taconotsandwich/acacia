package com.acacia.audio.input;

import android.os.IBinder;

/** Shell-only emulator fixture; AudioService still enforces the shell's routing permission. */
public final class DeviceConnection {
    public static void main(String[] args) throws ReflectiveOperationException {
        if (!android.os.Build.HARDWARE.equals("ranchu") && !android.os.Build.HARDWARE.equals("goldfish"))
            throw new IllegalStateException("Requires an owned Android emulator");
        int state = Integer.parseInt(args[0]);
        if (state != 0 && state != 1) throw new IllegalArgumentException("Expected 0 or 1");
        Class<?> services = Class.forName("android.os.ServiceManager");
        IBinder binder = (IBinder) services.getMethod("getService", String.class).invoke(null, "audio");
        Class<?> stub = Class.forName("android.media.IAudioService$Stub");
        Object audio = stub.getMethod("asInterface", IBinder.class).invoke(null, binder);
        Class<?> attributes = Class.forName("android.media.AudioDeviceAttributes");
        // DEVICE_OUT_REMOTE_SUBMIX is provided by the emulator's audio policy.
        // Its default profile uses address "0". This fixture only runs on the
        // owned emulator, with no other capture or virtual output active.
        Object device = attributes.getConstructor(int.class, String.class, String.class)
            .newInstance(0x8000, "0", "Acacia notification output");
        Class.forName("android.media.IAudioService")
            .getMethod("setWiredDeviceConnectionState", attributes, int.class, String.class)
            .invoke(audio, device, state, "Acacia notification acceptance");
    }
}
