namespace Acacia.Engine.Audio;

public static partial class Audio
{
    private const int ListenerSlots = 8;

    /// <summary>How many listener slots there are.</summary>
    public static int MaxListeners => ListenerSlots;

    /// <summary>Maximum number of distinct reverb return buses mixed concurrently.</summary>
    public static int MaxReverbBuses => 8;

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

    /// <summary>Every listener slot in order; an empty one is null.</summary>
    public static unsafe IReadOnlyList<AudioListener?> Listeners
    {
        get
        {
            FfiAudioListener* values = stackalloc FfiAudioListener[ListenerSlots];
            byte mask = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_get_listeners((IntPtr)values, ListenerSlots, (IntPtr)(&mask)),
                "Listener snapshot failed"
            );
            var result = new AudioListener?[ListenerSlots];
            for (int index = 0; index < ListenerSlots; index++)
                if ((mask & (1 << index)) != 0)
                    result[index] = AudioListener.FromNative(values[index]);
            return result;
        }
    }

    /// <summary>The zones a listener slot hears.</summary>
    public static unsafe ListenerZoneFilter GetListenerZoneFilter(int index)
    {
        RequireListenerIndex(index);
        byte dimension;
        uint layers;
        AudioInterop.Check(
            NativeMethods.acacia_audio_get_listener_zone_filter((uint)index, (IntPtr)(&dimension), (IntPtr)(&layers)),
            "Listener zone filter read failed"
        );
        return new((AudioGeometryDimension)dimension, layers);
    }

    /// <summary>Choose the zones a listener slot hears.</summary>
    public static void SetListenerZoneFilter(int index, ListenerZoneFilter filter)
    {
        RequireListenerIndex(index);
        AudioInterop.Check(
            NativeMethods.acacia_audio_set_listener_zone_filter((uint)index, (byte)filter.Dimension, filter.Layers),
            "Listener zone filter change failed"
        );
    }

    internal static void RequireListenerIndex(int index) =>
        AudioGuards.RequireParameter(index is >= 0 and < ListenerSlots, "listener", "listener index must be in 0..8");
}
