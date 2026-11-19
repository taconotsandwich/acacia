namespace Acacia.Engine;

/// <summary>How an HDR window falls back once the loudest voice drops.</summary>
public enum AudioHdrReleaseMode : byte
{
    /// <summary>The window falls 10 dB every release time.</summary>
    Linear,
    /// <summary>The window closes on its target with the release time as time constant.</summary>
    Exponential,
}

/// <summary>An HDR window: the loudest voice under a bus moves it and every voice under the bus follows.</summary>
public sealed record AudioHdrConfig
{
    /// <summary>Window top in decibels. Louder input moves the window up.</summary>
    public float ThresholdDb { get; init; } = -12f;
    /// <summary>Input decibels per output decibel above the threshold, at least one.</summary>
    public float Ratio { get; init; } = 4f;
    /// <summary>Time constant of the window moving up. Zero moves it within 32 frames.</summary>
    public float AttackSeconds { get; init; }
    /// <summary>How fast the window falls back, read by <see cref="ReleaseMode"/>.</summary>
    public float ReleaseSeconds { get; init; } = 1f;
    /// <summary>The shape of the fall back.</summary>
    public AudioHdrReleaseMode ReleaseMode { get; init; } = AudioHdrReleaseMode.Exponential;
}

public static partial class Audio
{
    /// <summary>Give a bus an HDR window, or clear it with null. A window change keeps the reduction it holds. A runtime update clears every window.</summary>
    public static void SetBusHdr(AudioBus bus, AudioHdrConfig? config)
    {
        ArgumentNullException.ThrowIfNull(bus);
        AudioInterop.Check(NativeMethods.acacia_audio_mix_set_bus_hdr(
                bus.Id.Value,
                config is null ? (byte)0 : (byte)1,
                config?.ThresholdDb ?? 0f,
                config?.Ratio ?? 0f,
                config?.AttackSeconds ?? 0f,
                config?.ReleaseSeconds ?? 0f,
                (byte)(config?.ReleaseMode ?? default)),
            "HDR window change failed");
    }
}
