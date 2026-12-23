using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Collections;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Wrapper-level tests for <see cref="KdTree3D{T}"/>. End-to-end FFI behavior is exercised
/// by the cross-crate Phase 9 integration suite.
/// </summary>
public class CollectionsKdTreeTests
{
    [Fact]
    public void NearestResult_DefaultStruct_HasZeroFields()
    {
        var r = new NearestResult3D<int>(7, new Vector3(1f, 2f, 3f), 4f);
        Assert.Equal(7, r.Value);
        Assert.Equal(new Vector3(1f, 2f, 3f), r.Position);
        Assert.Equal(4f, r.DistanceSq);
    }

    [Fact]
    public void NearestResultLayout_MatchesFfiNearestResult()
    {
        // Structural compatibility check: the FFI struct is { ulong, Vec3, float } (24 bytes).
        // Our managed NearestResult3D<T> does not need to be reinterpret-compatible; it's
        // constructed from the unpacked Ffi result. Just confirm the FFI shape is stable.
        Assert.Equal(24, Marshal.SizeOf<FfiNearestResult3D>());
    }

    [Fact]
    public void Build_RejectsNonFinitePointsBeforeNativeCall()
    {
        var points = new (Vector3 Position, int Value)[] { (new Vector3(0f, float.NaN, 0f), 1) };
        var planar = new (Vector2 Position, int Value)[] { (new Vector2(float.PositiveInfinity, 0f), 1) };

        Assert.Throws<ArgumentOutOfRangeException>(() => KdTree3D<int>.Build(points));
        Assert.Throws<ArgumentOutOfRangeException>(() => KdTree2D<int>.Build(planar));
    }

    [Fact]
    public void NearestResult2D_HoldsWhatItWasGiven()
    {
        var r = new NearestResult2D<string>("a", new Vector2(1f, 2f), 4f);
        Assert.Equal("a", r.Value);
        Assert.Equal(new Vector2(1f, 2f), r.Position);
        Assert.Equal(4f, r.DistanceSq);
        Assert.Equal(24, Marshal.SizeOf<FfiNearestResult2D>());
    }

    [Fact]
    public void Queries2D_RejectInvalidInputsBeforeNativeCall()
    {
        var tree = KdTree2D<int>.WrapBorrowed(123UL);
        var results = new NearestResult2D<int>[1];

        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Nearest(new Vector2(float.NaN, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.KNearest(Vector2.Zero, -1, results));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.WithinRadius(Vector2.Zero, -1f, results));
    }

    [Fact]
    public void Queries_RejectInvalidInputsBeforeNativeCall()
    {
        var tree = KdTree3D<int>.WrapBorrowed(123UL);
        var results = new NearestResult3D<int>[1];

        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Nearest(new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.KNearest(Vector3.Zero, -1, results));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tree.WithinRadius(Vector3.Zero, float.PositiveInfinity, Array.Empty<NearestResult3D<int>>())
        );
    }

    /// <summary>End-to-end FFI round trip. Skipped when native symbols aren't hosted.</summary>
    [Fact]
    public void RoundTrip_BuildNearestKNearestDispose()
    {
        if (!CollectionsFfiAvailability.KdTreeIsAvailable)
            return;

        var pts = new (Vector3 Position, long Value)[]
        {
            (new Vector3(0f, 0f, 0f), 1),
            (new Vector3(1f, 0f, 0f), 2),
            (new Vector3(2f, 0f, 0f), 3),
            (new Vector3(0f, 5f, 0f), 4),
            (new Vector3(0f, 0f, 9f), 5),
        };

        var tree = KdTree3D<long>.Build(pts);
        try
        {
            Assert.Equal(5, tree.Count);

            NearestResult3D<long>? nearest = tree.Nearest(new Vector3(0.1f, 0.0f, 0.0f));
            Assert.NotNull(nearest);
            Assert.Equal(1L, nearest!.Value.Value);

            Span<NearestResult3D<long>> kBuf = stackalloc NearestResult3D<long>[3];
            int k = tree.KNearest(new Vector3(0f, 0f, 0f), 3, kBuf);
            Assert.Equal(3, k);
            Assert.Equal(1L, kBuf[0].Value);
            // Two nearest after the query point itself are (1,0,0)=2 and (2,0,0)=3.
            Assert.Contains(kBuf[..k].ToArray(), r => r.Value == 2L);
            Assert.Contains(kBuf[..k].ToArray(), r => r.Value == 3L);

            Span<NearestResult3D<long>> radBuf = stackalloc NearestResult3D<long>[8];
            int rCount = tree.WithinRadius(new Vector3(0f, 0f, 0f), 2.5f, radBuf);
            Assert.Equal(3, rCount);

            // A span too short for the k nearest takes the closest and still learns how many there are.
            Span<NearestResult3D<long>> one = stackalloc NearestResult3D<long>[1];
            Assert.Equal(3, tree.KNearest(Vector3.Zero, 3, one));
            Assert.Equal(1L, one[0].Value);
            Assert.Equal(5, tree.KNearest(Vector3.Zero, int.MaxValue, Span<NearestResult3D<long>>.Empty));

            // A list is cleared and grown to hold every result.
            var kList = new List<NearestResult3D<long>> { new(99L, Vector3.Zero, 0f) };
            Assert.Equal(5, tree.KNearest(Vector3.Zero, 10, kList));
            Assert.Equal([1L, 2L, 3L, 4L, 5L], kList.Select(r => r.Value));

            var radiusList = new List<NearestResult3D<long>>();
            Assert.Equal(3, tree.WithinRadius(Vector3.Zero, 2.5f, radiusList));
            Assert.Equal([1L, 2L, 3L], radiusList.Select(r => r.Value).Order());
            Assert.Equal(3, tree.WithinRadius(Vector3.Zero, 2.5f, one));
            Assert.False(tree.IsEmpty);

            using KdTree3D<long> empty = KdTree3D<long>.Empty();
            Assert.True(empty.IsEmpty);
            Assert.Equal(0, empty.Count);
            Assert.Null(empty.Nearest(Vector3.Zero));

            // Any value type works: the values stay in managed memory beside the native index.
            using KdTree3D<string> names = KdTree3D<string>.Build([
                (Vector3.Zero, "origin"),
                (new Vector3(4f, 0f, 0f), "east"),
            ]);
            Assert.Equal("east", names.Nearest(new Vector3(3f, 0f, 0f))!.Value.Value);
            var closest = new List<NearestResult3D<string>>();
            Assert.Equal(2, names.KNearest(Vector3.Zero, 2, closest));
            Assert.Equal(["origin", "east"], closest.Select(r => r.Value));

            using KdTree2D<string> planar = KdTree2D<string>.Build([
                (Vector2.Zero, "origin"),
                (new Vector2(3f, 0f), "east"),
                (new Vector2(0f, 10f), "north"),
            ]);
            Assert.Equal(3, planar.Count);
            Assert.False(planar.IsEmpty);
            NearestResult2D<string> hit = planar.Nearest(new Vector2(2.5f, 0f))!.Value;
            Assert.Equal(("east", new Vector2(3f, 0f), 0.25f), (hit.Value, hit.Position, hit.DistanceSq));
            Span<NearestResult2D<string>> pair = new NearestResult2D<string>[2];
            Assert.Equal(3, planar.KNearest(Vector2.Zero, 3, pair));
            Assert.Equal(["origin", "east"], pair.ToArray().Select(r => r.Value));
            var nearby = new List<NearestResult2D<string>>();
            Assert.Equal(2, planar.WithinRadius(Vector2.Zero, 5f, nearby));
            Assert.Equal(["east", "origin"], nearby.Select(r => r.Value).Order());
            Assert.Equal(3, planar.KNearest(Vector2.Zero, 5, nearby));
            Assert.Equal(2, planar.WithinRadius(Vector2.Zero, 5f, pair));
            using KdTree2D<string> none = KdTree2D<string>.Empty();
            Assert.True(none.IsEmpty);
            Assert.Null(none.Nearest(Vector2.Zero));
        }
        finally
        {
            tree.Dispose();
        }

        Assert.Throws<ObjectDisposedException>(() => tree.Count);
    }
}
