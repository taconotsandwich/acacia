using System;

namespace Acacia.Engine.Cinemachine;

/// <summary>
/// A minimal keyframed scalar curve with piecewise-linear interpolation. Keys
/// are stored as parallel <see cref="Times"/> / <see cref="Values"/> arrays kept
/// sorted by time. Sampling below the first key clamps to the first value and
/// above the last key clamps to the last value. This backs SignalAsset and any
/// other place a small designer-authored response curve is needed.
/// </summary>
public sealed class AnimationCurve
{
    /// <summary>Key times, ascending. Parallel to <see cref="Values"/>.</summary>
    public float[] Times { get; }

    /// <summary>Key values. Parallel to <see cref="Times"/>.</summary>
    public float[] Values { get; }

    /// <summary>Creates an empty curve. <see cref="Evaluate"/> always returns 0.</summary>
    public AnimationCurve()
    {
        Times = Array.Empty<float>();
        Values = Array.Empty<float>();
    }

    /// <summary>
    /// Creates a curve from parallel time/value arrays. The arrays must be the
    /// same length; the keys are copied and sorted by ascending time so callers
    /// need not pre-sort.
    /// </summary>
    public AnimationCurve(float[] times, float[] values)
    {
        ArgumentNullException.ThrowIfNull(times);
        ArgumentNullException.ThrowIfNull(values);
        if (times.Length != values.Length)
        {
            throw new ArgumentException(
                $"times ({times.Length}) and values ({values.Length}) must have equal length.");
        }

        // Copy then sort both arrays together by time so the curve owns its data
        // and stays well-formed regardless of input ordering.
        var sortedTimes = (float[])times.Clone();
        var sortedValues = (float[])values.Clone();
        for (int i = 0; i < sortedTimes.Length; i++)
        {
            RuntimeReferenceGuards.RequireFinite(sortedTimes[i], $"{nameof(times)}[{i}]");
            RuntimeReferenceGuards.RequireFinite(sortedValues[i], $"{nameof(values)}[{i}]");
        }
        Array.Sort(sortedTimes, sortedValues);
        for (int i = 1; i < sortedTimes.Length; i++)
        {
            if (sortedTimes[i] <= sortedTimes[i - 1])
                throw new ArgumentException("AnimationCurve key times must be unique.", nameof(times));
        }

        Times = sortedTimes;
        Values = sortedValues;
    }

    /// <summary>Number of keys in the curve.</summary>
    public int KeyCount => Times.Length;

    /// <summary>
    /// Samples the curve at time <paramref name="t"/>. Returns 0 for an empty
    /// curve, the single value for a one-key curve, the clamped endpoint value
    /// outside the key range, and a linear blend between the two surrounding keys
    /// otherwise.
    /// </summary>
    public float Evaluate(float t)
    {
        RuntimeReferenceGuards.RequireFinite(t, nameof(t));

        int count = Times.Length;
        if (count == 0) return 0f;
        if (count == 1) return Values[0];

        if (t <= Times[0]) return Values[0];
        if (t >= Times[count - 1]) return Values[count - 1];

        // Binary search for the first key whose time is greater than t; the
        // surrounding segment is [hi - 1, hi].
        int lo = 0;
        int hi = count - 1;
        while (lo + 1 < hi)
        {
            int mid = (lo + hi) / 2;
            if (Times[mid] <= t) lo = mid;
            else hi = mid;
        }

        float t0 = Times[lo];
        float t1 = Times[hi];
        float span = t1 - t0;
        if (span <= 0f) return Values[lo];

        float k = (t - t0) / span;
        return Values[lo] + (Values[hi] - Values[lo]) * k;
    }
}
