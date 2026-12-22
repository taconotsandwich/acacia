#nullable enable

using System.Buffers;
using System.Numerics;

namespace Acacia.Engine.Water;

/// <summary>
/// Queries of the water in the world. A query reads the surfaces as the last fixed step
/// left them, so the answer is the same on every machine and a surface edited this frame
/// moves the water from the next fixed step on.
/// </summary>
public static class Water
{
    /// <summary>
    /// Sample the water over <paramref name="position"/>. Returns false where no water
    /// covers it. Where surfaces overlap, the one nearest the position's height answers.
    /// </summary>
    public static bool TrySample(Vector3 position, out WaterSample sample)
    {
        Span<WaterSample> samples = stackalloc WaterSample[1];
        Span<bool> found = stackalloc bool[1];
        SampleMany(stackalloc Vector3[] { position }, samples, found);
        sample = samples[0];
        return found[0];
    }

    /// <summary>
    /// Sample the water over each of <paramref name="positions"/>. Where water covers a
    /// position its sample goes to <paramref name="samples"/> and true to
    /// <paramref name="found"/>; elsewhere <paramref name="found"/> is false and the
    /// sample is the default. Returns how many positions have water over them.
    /// </summary>
    public static int SampleMany(ReadOnlySpan<Vector3> positions, Span<WaterSample> samples, Span<bool> found)
    {
        int count = positions.Length;
        if (samples.Length < count)
            throw new ArgumentException("Destination sample span is shorter than the position batch.", nameof(samples));
        if (found.Length < count)
            throw new ArgumentException("Destination found span is shorter than the position batch.", nameof(found));
        if (count == 0)
            return 0;
        for (int i = 0; i < count; i++)
            RuntimeReferenceGuards.RequireFinite(positions[i], nameof(positions));

        Vec3[] nativePositions = ArrayPool<Vec3>.Shared.Rent(count);
        FfiWaterSample[] nativeSamples = ArrayPool<FfiWaterSample>.Shared.Rent(count);
        byte[] nativeFound = ArrayPool<byte>.Shared.Rent(count);
        try
        {
            for (int i = 0; i < count; i++)
                nativePositions[i] = new Vec3
                {
                    X = positions[i].X,
                    Y = positions[i].Y,
                    Z = positions[i].Z,
                };

            unsafe
            {
                fixed (Vec3* positionPtr = nativePositions)
                fixed (FfiWaterSample* samplePtr = nativeSamples)
                fixed (byte* foundPtr = nativeFound)
                {
                    StatusCode status = NativeMethods.acacia_water_sample(
                        (IntPtr)positionPtr,
                        (IntPtr)samplePtr,
                        (IntPtr)foundPtr,
                        (UIntPtr)count
                    );
                    if (status != StatusCode.Ok)
                        throw new InvalidOperationException(NativeErrors.Describe("Water sample batch failed", status));
                }
            }

            int hits = 0;
            for (int i = 0; i < count; i++)
            {
                found[i] = nativeFound[i] != 0;
                if (!found[i])
                {
                    samples[i] = default;
                    continue;
                }
                FfiWaterSample native = nativeSamples[i];
                samples[i] = new WaterSample(
                    native.Height,
                    new Vector3(native.Normal.X, native.Normal.Y, native.Normal.Z),
                    native.ErrorBound
                );
                hits++;
            }
            return hits;
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(nativeFound);
            ArrayPool<FfiWaterSample>.Shared.Return(nativeSamples);
            ArrayPool<Vec3>.Shared.Return(nativePositions);
        }
    }

    /// <summary>
    /// Sample the water over each of <paramref name="positions"/> into
    /// <paramref name="samples"/>: clears it, then adds one entry per position, in order,
    /// null where no water covers the position. Returns how many positions have water over
    /// them.
    /// </summary>
    public static int SampleMany(ReadOnlySpan<Vector3> positions, List<WaterSample?> samples)
    {
        ArgumentNullException.ThrowIfNull(samples);
        int count = positions.Length;
        WaterSample[] hits = ArrayPool<WaterSample>.Shared.Rent(count);
        bool[] found = ArrayPool<bool>.Shared.Rent(count);
        try
        {
            int wet = SampleMany(positions, hits.AsSpan(0, count), found.AsSpan(0, count));
            samples.Clear();
            samples.EnsureCapacity(count);
            for (int i = 0; i < count; i++)
                samples.Add(found[i] ? hits[i] : null);
            return wet;
        }
        finally
        {
            ArrayPool<bool>.Shared.Return(found);
            ArrayPool<WaterSample>.Shared.Return(hits);
        }
    }
}
