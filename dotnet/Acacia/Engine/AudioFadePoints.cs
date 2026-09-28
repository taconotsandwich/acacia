namespace Acacia.Engine;

/// <summary>A value at an absolute DSP sample; the automation target defines its meaning. Shape controls the transition to the following point.</summary>
public readonly record struct AudioAutomationPoint(ulong DspSample, float Value, FadeShape Shape = FadeShape.Linear)
{
    internal FfiAudioAutomationPoint ToNative()
    {
        RuntimeReferenceGuards.RequireFinite(Value, nameof(Value));
        if (!Enum.IsDefined(Shape)) throw new ArgumentOutOfRangeException(nameof(Shape));
        return new FfiAudioAutomationPoint { DspSample = DspSample, Value = Value, Shape = (byte)Shape };
    }
}

internal static class AudioFadePoints
{
    internal const int MaxPoints = 4096;

    private static FfiAudioAutomationPoint Resolve(AudioAutomationPoint point)
    {
        AudioGuards.RequireNonNegative(point.Value, nameof(point.Value));
        return point.ToNative();
    }

    internal static unsafe void Set(byte target, uint id, ReadOnlySpan<AudioAutomationPoint> points)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan(points.Length, MaxPoints);
        var native = new FfiAudioAutomationPoint[points.Length];
        for (int i = 0; i < points.Length; i++)
        {
            native[i] = Resolve(points[i]);
            if (i > 0 && points[i].DspSample <= points[i - 1].DspSample)
                throw new ArgumentException("Fade points must have strictly increasing samples", nameof(points));
        }
        fixed (FfiAudioAutomationPoint* pointer = native)
            AudioInterop.Check(NativeMethods.acacia_audio_set_fade_points(target, id, (IntPtr)pointer, native.Length),
                "Audio fade curve change failed");
    }

    internal static void Add(byte target, uint id, AudioAutomationPoint point)
    {
        FfiAudioAutomationPoint native = Resolve(point);
        AudioInterop.Check(NativeMethods.acacia_audio_add_fade_point(target, id, native.DspSample, native.Value, native.Shape),
            "Audio fade point change failed");
    }

    internal static void Remove(byte target, uint id, ulong first, ulong last)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(last, first);
        AudioInterop.Check(NativeMethods.acacia_audio_remove_fade_points(target, id, first, last),
            "Audio fade point removal failed");
    }

    internal static unsafe AudioAutomationPoint[] Get(byte target, uint id)
    {
        int count = NativeMethods.acacia_audio_get_fade_points(target, id, IntPtr.Zero, 0);
        for (int attempt = 0; attempt < 3; attempt++)
        {
            if (count < 0 || count > MaxPoints)
                throw new InvalidOperationException("Audio fade point read failed");
            var native = new FfiAudioAutomationPoint[count];
            int actual;
            fixed (FfiAudioAutomationPoint* pointer = native)
                actual = NativeMethods.acacia_audio_get_fade_points(target, id, (IntPtr)pointer, native.Length);
            if (actual < 0 || actual > MaxPoints)
                throw new InvalidOperationException("Audio fade point read failed");
            if (actual <= count)
            {
                var points = new AudioAutomationPoint[actual];
                for (int i = 0; i < actual; i++)
                    points[i] = new AudioAutomationPoint(native[i].DspSample, native[i].Value, (FadeShape)native[i].Shape);
                return points;
            }
            count = actual;
        }
        throw new InvalidOperationException("Audio fade curve changed repeatedly during the read");
    }
}
