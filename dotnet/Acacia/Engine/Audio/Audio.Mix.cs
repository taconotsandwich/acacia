namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>
    /// Give a bus an HDR window, or clear it with null. A window change keeps the reduction it holds. A runtime update
    /// clears every window.
    /// </summary>
    public static void SetBusHdr(AudioBus bus, AudioHdrConfig? config)
    {
        ArgumentNullException.ThrowIfNull(bus);
        AudioInterop.Check(
            NativeMethods.acacia_audio_mix_set_bus_hdr(
                bus.Id.Value,
                config is null ? (byte)0 : (byte)1,
                config?.ThresholdDb ?? 0f,
                config?.Ratio ?? 0f,
                config?.AttackSeconds ?? 0f,
                config?.ReleaseSeconds ?? 0f,
                (byte)(config?.ReleaseMode ?? default)
            ),
            "HDR window change failed"
        );
    }
}
