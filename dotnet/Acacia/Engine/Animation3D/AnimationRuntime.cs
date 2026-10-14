#nullable enable
namespace Acacia.Engine.Animation3D;

public readonly record struct ClipStreamingBudget(float LookaheadSeconds, uint MaxPrefetchSegments);

/// <summary>Segment residency counters. ReferencedSerializedBytes measures serialized payloads, not decoded heap or GPU memory.</summary>
public readonly record struct ClipStreamingStats(
    uint ReferencedSegments, ulong ReferencedSerializedBytes, uint PrefetchSegments,
    uint RefusedPrefetches, uint LoadingSegments, ulong EvictedSegments);

/// <summary>Settings for the engine's animation runtime, shared by its animators.</summary>
public static class AnimationRuntime
{
    public static unsafe ClipStreamingBudget StreamingBudget
    {
        get
        {
            FfiClipStreamingBudget value;
            Check(NativeMethods.acacia_animation_get_streaming_budget((nint)(&value)));
            return new(value.LookaheadSeconds, value.MaxPrefetchSegments);
        }
        set
        {
            if (!float.IsFinite(value.LookaheadSeconds) || value.LookaheadSeconds < 0)
                throw new ArgumentOutOfRangeException(nameof(value));
            Check(NativeMethods.acacia_animation_set_streaming_budget(value.LookaheadSeconds, value.MaxPrefetchSegments));
        }
    }

    public static unsafe ClipStreamingStats GetStreamingStats()
    {
        FfiClipStreamingStats value;
        Check(NativeMethods.acacia_animation_streaming_stats((nint)(&value)));
        return new(value.ReferencedSegments, value.ReferencedBytes, value.PrefetchSegments,
            value.RefusedPrefetches, value.LoadingSegments, value.EvictedSegments);
    }

    /// <summary>Intervals in update frames by bone LOD; the last covers higher LOD levels.</summary>
    public static unsafe byte[] GetEvaluationCadence()
    {
        Span<byte> values = stackalloc byte[256];
        int count;
        fixed (byte* pointer = values)
            Check(NativeMethods.acacia_animation_get_cadence((nint)pointer, values.Length, (nint)(&count)));
        if ((uint)count > 256) throw new InvalidDataException("Invalid animation cadence length.");
        return values[..count].ToArray();
    }

    /// <summary>Only frame-clock visual-only animators are cadenced; simulation-critical ones always evaluate.</summary>
    public static unsafe void SetEvaluationCadence(ReadOnlySpan<byte> frameIntervals)
    {
        if (frameIntervals.Length > 256 || frameIntervals.Contains((byte)0))
            throw new ArgumentOutOfRangeException(nameof(frameIntervals));
        fixed (byte* pointer = frameIntervals)
            Check(NativeMethods.acacia_animation_set_cadence((nint)pointer, frameIntervals.Length));
    }

    internal static void Check(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"Animation runtime operation failed ({status})"));
    }
}
