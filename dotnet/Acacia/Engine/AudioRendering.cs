namespace Acacia.Engine;

/// <summary>Whether the physical output or application advances the mixer.</summary>
public enum AudioOutputMode : byte
{
    Realtime = 0,
    Manual = 1,
}

public static unsafe partial class Audio
{
    /// <summary>Active mode, or null when no renderer is installed.</summary>
    public static AudioOutputMode? OutputMode => NativeMethods.acacia_audio_get_output_mode() switch
    {
        0 => AudioOutputMode.Realtime,
        1 => AudioOutputMode.Manual,
        255 => null,
        _ => throw new InvalidOperationException(NativeErrors.Describe("Audio output mode read failed")),
    };

    public static bool OutputModePending => AudioInterop.ReadBool(
        NativeMethods.acacia_audio_output_mode_pending(), "Audio output mode pending read failed");

    /// <summary>Request a mode change before the next frame. Browser handoff may take additional frames.
    /// Completion raises OnOutputDeviceChanged or OnOutputDeviceFailed and preserves mixer state.</summary>
    public static void SetOutputMode(AudioOutputMode mode)
    {
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        AudioInterop.Check(NativeMethods.acacia_audio_set_output_mode((byte)mode), "Audio output mode change failed");
    }

    /// <summary>Fill whole interleaved frames at MixFormat in manual mode. The clock advances by the
    /// requested frames; Paused fills silence without advancing. A pending mode change rejects rendering.</summary>
    public static void Render(Span<float> samples)
    {
        fixed (float* output = samples)
            AudioInterop.Check(NativeMethods.acacia_audio_render((IntPtr)output, (uint)samples.Length), "Manual audio render failed");
    }

    public static float[] Render(int frames)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(frames);
        AudioPcmFormat format = MixFormat ?? throw new InvalidOperationException("Audio has no renderer");
        float[] samples = new float[checked(frames * format.Channels)];
        Render(samples.AsSpan());
        return samples;
    }
}
