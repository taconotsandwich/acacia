namespace Acacia.Engine;

/// <summary>A DSP-clock gain multiplier. Shape controls the transition to the following point.</summary>
public readonly record struct AudioFadePoint(ulong DspSample, float Volume, FadeShape Shape = FadeShape.Linear);

internal static class AudioFadePoints
{
    internal const int MaxPoints = 4096;

    private static FfiAudioFadePoint Resolve(AudioFadePoint point)
    {
        AudioGuards.RequireNonNegative(point.Volume, nameof(point.Volume));
        if (!Enum.IsDefined(point.Shape))
            throw new ArgumentOutOfRangeException(nameof(point.Shape));
        return new FfiAudioFadePoint { DspSample = point.DspSample, Volume = point.Volume, Shape = (byte)point.Shape };
    }

    internal static unsafe void Set(byte target, uint id, ReadOnlySpan<AudioFadePoint> points)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan(points.Length, MaxPoints);
        var native = new FfiAudioFadePoint[points.Length];
        for (int i = 0; i < points.Length; i++)
        {
            native[i] = Resolve(points[i]);
            if (i > 0 && points[i].DspSample <= points[i - 1].DspSample)
                throw new ArgumentException("Fade points must have strictly increasing samples", nameof(points));
        }
        fixed (FfiAudioFadePoint* pointer = native)
            AudioInterop.Check(NativeMethods.acacia_audio_set_fade_points(target, id, (IntPtr)pointer, native.Length),
                "Audio fade curve change failed");
    }

    internal static void Add(byte target, uint id, AudioFadePoint point)
    {
        FfiAudioFadePoint native = Resolve(point);
        AudioInterop.Check(NativeMethods.acacia_audio_add_fade_point(target, id, native.DspSample, native.Volume, native.Shape),
            "Audio fade point change failed");
    }

    internal static void Remove(byte target, uint id, ulong first, ulong last)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(last, first);
        AudioInterop.Check(NativeMethods.acacia_audio_remove_fade_points(target, id, first, last),
            "Audio fade point removal failed");
    }

    internal static unsafe AudioFadePoint[] Get(byte target, uint id)
    {
        int count = NativeMethods.acacia_audio_get_fade_points(target, id, IntPtr.Zero, 0);
        for (int attempt = 0; attempt < 3; attempt++)
        {
            if (count < 0 || count > MaxPoints)
                throw new InvalidOperationException("Audio fade point read failed");
            var native = new FfiAudioFadePoint[count];
            int actual;
            fixed (FfiAudioFadePoint* pointer = native)
                actual = NativeMethods.acacia_audio_get_fade_points(target, id, (IntPtr)pointer, native.Length);
            if (actual < 0 || actual > MaxPoints)
                throw new InvalidOperationException("Audio fade point read failed");
            if (actual <= count)
            {
                var points = new AudioFadePoint[actual];
                for (int i = 0; i < actual; i++)
                    points[i] = new AudioFadePoint(native[i].DspSample, native[i].Volume, (FadeShape)native[i].Shape);
                return points;
            }
            count = actual;
        }
        throw new InvalidOperationException("Audio fade curve changed repeatedly during the read");
    }
}
