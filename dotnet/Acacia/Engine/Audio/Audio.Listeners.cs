namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public const int MaxListeners = 8;

    /// <summary>Maximum number of distinct reverb return buses mixed concurrently.</summary>
    public const int MaxReverbBuses = 8;

    public static unsafe AudioListener? GetListener(int index)
    {
        RequireListenerIndex(index);
        FfiAudioListener value = default;
        byte present = 0;
        AudioInterop.Check(
            NativeMethods.acacia_audio_get_listener((uint)index, (IntPtr)(&value), (IntPtr)(&present)),
            "Listener read failed"
        );
        return present != 0 ? AudioListener.FromNative(value) : null;
    }

    public static unsafe void SetListener(int index, AudioListener? listener)
    {
        RequireListenerIndex(index);
        FfiAudioListener value = listener?.ToNative() ?? default;
        AudioInterop.Check(
            NativeMethods.acacia_audio_set_listener((uint)index, listener.HasValue ? (IntPtr)(&value) : IntPtr.Zero),
            "Listener update failed"
        );
    }

    public static unsafe AudioListener?[] Listeners
    {
        get
        {
            FfiAudioListener* values = stackalloc FfiAudioListener[MaxListeners];
            byte mask = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_get_listeners((IntPtr)values, MaxListeners, (IntPtr)(&mask)),
                "Listener snapshot failed"
            );
            var result = new AudioListener?[MaxListeners];
            for (int index = 0; index < MaxListeners; index++)
                if ((mask & (1 << index)) != 0)
                    result[index] = AudioListener.FromNative(values[index]);
            return result;
        }
    }

    internal static void RequireListenerIndex(int index)
    {
        if (index < 0 || index >= MaxListeners)
            throw new ArgumentOutOfRangeException(nameof(index));
    }
}
