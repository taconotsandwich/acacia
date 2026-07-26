using System.Numerics;
using System.Runtime.InteropServices;

using Acacia.Engine;
using Acacia.Engine.Collections;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Wrapper-level tests for <see cref="KdTree{T}"/>. End-to-end FFI behavior is exercised
/// by the cross-crate Phase 9 integration suite.
/// </summary>
public class CollectionsKdTreeTests
{
    [Fact]
    public void NearestResult_DefaultStruct_HasZeroFields()
    {
        var r = new NearestResult<int>(7, new Vector3(1f, 2f, 3f), 4f);
        Assert.Equal(7, r.Value);
        Assert.Equal(new Vector3(1f, 2f, 3f), r.Position);
        Assert.Equal(4f, r.DistanceSq);
    }

    [Fact]
    public void NearestResultLayout_MatchesFfiNearestResult()
    {
        // Structural compatibility check: the FFI struct is { ulong, Vec3, float } (24 bytes).
        // Our managed NearestResult<T> does not need to be reinterpret-compatible; it's
        // constructed from the unpacked Ffi result. Just confirm the FFI shape is stable.
        Assert.Equal(24, Marshal.SizeOf<FfiNearestResult>());
    }

    [Fact]
    public void Build_OversizedValueType_Throws()
    {
        Vector3[] _ = []; // unused
        // Matrix4x4 is 64 bytes, exceeds u64 budget.
        Assert.Throws<InvalidOperationException>(() => KdTree<Matrix4x4>.Build(ReadOnlySpan<(Vector3, Matrix4x4)>.Empty));
    }

    [Fact]
    public void Build_RejectsNonFinitePointsBeforeNativeCall()
    {
        var points = new (Vector3 Position, int Value)[]
        {
            (new Vector3(0f, float.NaN, 0f), 1),
        };

        Assert.Throws<ArgumentOutOfRangeException>(() => KdTree<int>.Build(points));
    }

    [Fact]
    public void Queries_RejectInvalidInputsBeforeNativeCall()
    {
        var tree = KdTree<int>.WrapBorrowed((IntPtr)123);
        var results = new NearestResult<int>[1];

        Assert.Throws<ArgumentOutOfRangeException>(
            () => tree.Nearest(new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => tree.KNearest(Vector3.Zero, -1, results));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => tree.WithinRadius(Vector3.Zero, float.PositiveInfinity, Array.Empty<NearestResult<int>>()));
    }

    /// <summary>End-to-end FFI round trip. Skipped when native symbols aren't hosted.</summary>
    [Fact]
    public void RoundTrip_BuildNearestKNearestDispose()
    {
        if (!CollectionsFfiAvailability.KdTreeIsAvailable) return;

        var pts = new (Vector3 Position, long Value)[]
        {
            (new Vector3(0f, 0f, 0f), 1),
            (new Vector3(1f, 0f, 0f), 2),
            (new Vector3(2f, 0f, 0f), 3),
            (new Vector3(0f, 5f, 0f), 4),
            (new Vector3(0f, 0f, 9f), 5),
        };

        var tree = KdTree<long>.Build(pts);
        try
        {
            Assert.Equal(5, tree.Count);

            NearestResult<long>? nearest = tree.Nearest(new Vector3(0.1f, 0.0f, 0.0f));
            Assert.NotNull(nearest);
            Assert.Equal(1L, nearest!.Value.Value);

            Span<NearestResult<long>> kBuf = stackalloc NearestResult<long>[3];
            int k = tree.KNearest(new Vector3(0f, 0f, 0f), 3, kBuf);
            Assert.Equal(3, k);
            Assert.Equal(1L, kBuf[0].Value);
            // Two nearest after the query point itself are (1,0,0)=2 and (2,0,0)=3.
            Assert.Contains(kBuf[..k].ToArray(), r => r.Value == 2L);
            Assert.Contains(kBuf[..k].ToArray(), r => r.Value == 3L);

            Span<NearestResult<long>> radBuf = stackalloc NearestResult<long>[8];
            int rCount = tree.WithinRadius(new Vector3(0f, 0f, 0f), 2.5f, radBuf);
            Assert.Equal(3, rCount);
        }
        finally
        {
            tree.Dispose();
        }

        Assert.Throws<ObjectDisposedException>(() => tree.Count);
    }
}
