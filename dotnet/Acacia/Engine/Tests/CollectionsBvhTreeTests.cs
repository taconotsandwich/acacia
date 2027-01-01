using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Collections;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Wrapper-level tests for <see cref="BvhTree3D{T}"/>. End-to-end FFI behavior is exercised
/// by the cross-crate Phase 9 integration suite.
/// </summary>
public class CollectionsBvhTreeTests
{
    [Fact]
    public void BvhHandle_Equality()
    {
        var a = new BvhHandle(5, 1);
        var b = new BvhHandle(5, 1);
        var c = new BvhHandle(5, 2);

        Assert.Equal(a, b);
        Assert.True(a == b);
        Assert.NotEqual(a, c);
        Assert.True(a != c);
        Assert.Equal(a.GetHashCode(), b.GetHashCode());
    }

    [Fact]
    public void RayHit_Constructor_PreservesFields()
    {
        var hit = new RayHit<int>(42, 7.5f);
        Assert.Equal(42, hit.Value);
        Assert.Equal(7.5f, hit.Distance);
    }

    [Fact]
    public void FfiRayHitLayout_IsStable()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiRayHit>());
    }

    [Fact]
    public void QuerySphere_RejectsInvalidInputsBeforeNativeCall()
    {
        var tree = BvhTree3D<int>.WrapBorrowed(123UL);

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tree.QuerySphere(new Vector3(float.NaN, 0f, 0f), 1f, new int[1])
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.QuerySphere(Vector3.Zero, -0.01f, new List<int>()));
    }

    [Fact]
    public void Raycast_RejectsInvalidInputsBeforeNativeCall()
    {
        var tree = BvhTree3D<int>.WrapBorrowed(123UL);
        var results = new RayHit<int>[1];

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tree.RaycastAll(new Vector3(float.NaN, 0f, 0f), Vector3.UnitX, 1f, results)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.RaycastAll(Vector3.Zero, Vector3.Zero, 1f, results));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tree.RaycastAll(Vector3.Zero, Vector3.UnitX, 0f, Array.Empty<RayHit<int>>())
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Raycast(Vector3.Zero, Vector3.UnitX, float.NaN, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Raycast(Vector3.Zero, Vector3.Zero, 1f, out _));
    }

    [Fact]
    public void PointAndNearest_RejectPointsThatAreNotFiniteBeforeNativeCall()
    {
        var tree = BvhTree3D<int>.WrapBorrowed(123UL);
        var point = new Vector3(0f, float.PositiveInfinity, 0f);

        Assert.Throws<ArgumentOutOfRangeException>(() => tree.QueryPoint(point, new int[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.QueryPoint(point, new List<int>()));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Nearest(point));
    }

    /// <summary>End-to-end FFI round trip. Skipped when native symbols aren't hosted.</summary>
    [Fact]
    public void RoundTrip_BuildRaycastDispose()
    {
        if (!CollectionsFfiAvailability.BvhTreeIsAvailable)
            return;

        var elements = new (Aabb3D Bounds, long Value)[]
        {
            (Aabb3D.FromCenterHalfExtents(new Vector3(0f, 0f, 0f), new Vector3(0.5f)), 1),
            (Aabb3D.FromCenterHalfExtents(new Vector3(3f, 0f, 0f), new Vector3(0.5f)), 2),
            (Aabb3D.FromCenterHalfExtents(new Vector3(6f, 0f, 0f), new Vector3(0.5f)), 3),
        };

        var tree = BvhTree3D<long>.Build(elements);
        try
        {
            Assert.Equal(3, tree.Count);

            Span<long> overlaps = stackalloc long[4];
            int n = tree.QueryAabb(Aabb3D.FromCenterHalfExtents(new Vector3(3f, 0f, 0f), new Vector3(1f)), overlaps);
            Assert.Equal(1, n);
            Assert.Equal(2L, overlaps[0]);

            Span<RayHit<long>> hits = stackalloc RayHit<long>[8];
            int hitCount = tree.RaycastAll(
                origin: new Vector3(-2f, 0f, 0f),
                direction: new Vector3(1f, 0f, 0f),
                maxDistance: 100f,
                results: hits
            );
            Assert.Equal(3, hitCount);
            // Ordered by ascending entry distance.
            Assert.Equal(1L, hits[0].Value);
            Assert.Equal(2L, hits[1].Value);
            Assert.Equal(3L, hits[2].Value);
            Assert.True(hits[0].Distance <= hits[1].Distance);
            Assert.True(hits[1].Distance <= hits[2].Distance);

            // A span too short for every hit takes the nearest and still learns the total.
            Span<RayHit<long>> nearest = stackalloc RayHit<long>[1];
            Assert.Equal(3, tree.RaycastAll(new Vector3(-2f, 0f, 0f), Vector3.UnitX, 100f, nearest));
            Assert.Equal(1L, nearest[0].Value);

            // A list is cleared and grown to hold every hit.
            var hitList = new List<RayHit<long>> { new(99L, 0f) };
            Assert.Equal(3, tree.RaycastAll(new Vector3(-2f, 0f, 0f), Vector3.UnitX, 100f, hitList));
            Assert.Equal([1L, 2L, 3L], hitList.Select(hit => hit.Value));

            var overlapList = new List<long> { 99L };
            Aabb3D everything = Aabb3D.FromCenterHalfExtents(new Vector3(3f, 0f, 0f), new Vector3(10f));
            Assert.Equal(3, tree.QueryAabb(everything, overlapList));
            Assert.Equal([1L, 2L, 3L], overlapList.Order());
            Assert.Equal(3, tree.QueryAabb(everything, Span<long>.Empty));

            // Insert grows the tree and triggers a native rebuild.
            BvhHandle h = tree.Insert(Aabb3D.FromCenterHalfExtents(new Vector3(9f, 0f, 0f), new Vector3(0.5f)), 4L);
            Assert.Equal(4, tree.Count);

            // Update moves an element: the sphere that found it no longer does.
            var sphereHits = new List<long>();
            Assert.Equal(1, tree.QuerySphere(new Vector3(9f, 0f, 0f), 0.25f, sphereHits));
            Assert.Equal([4L], sphereHits);
            Assert.True(tree.Update(h, Aabb3D.FromCenterHalfExtents(new Vector3(20f, 0f, 0f), new Vector3(0.5f))));
            Assert.Equal(0, tree.QuerySphere(new Vector3(9f, 0f, 0f), 0.25f, sphereHits));
            Assert.Empty(sphereHits);
            Span<long> one = stackalloc long[1];
            Assert.Equal(2, tree.QuerySphere(new Vector3(1.5f, 0f, 0f), 1.25f, one));

            Assert.True(tree.Remove(h));
            Assert.Equal(3, tree.Count);

            // The first hit, the elements at a point and the nearest element.
            Assert.True(tree.Raycast(new Vector3(10f, 0f, 0f), -Vector3.UnitX, 100f, out RayHit<long> first));
            Assert.Equal((3L, 3.5f), (first.Value, first.Distance));
            Assert.False(tree.Raycast(new Vector3(10f, 0f, 0f), Vector3.UnitY, 100f, out first));
            Assert.Equal(1, tree.QueryPoint(new Vector3(3.25f, 0f, 0f), one));
            Assert.Equal(2L, one[0]);
            var atPoint = new List<long> { 99L };
            Assert.Equal(0, tree.QueryPoint(new Vector3(1.5f, 0f, 0f), atPoint));
            Assert.Empty(atPoint);
            NearestResult3D<long> closest = tree.Nearest(new Vector3(3f, 4f, 0f))!.Value;
            Assert.Equal(
                (2L, new Vector3(3f, 0.5f, 0f), 12.25f),
                (closest.Value, closest.Position, closest.DistanceSq)
            );

            using BvhTree3D<long> batch = BvhTree3D<long>.Empty();
            Assert.True(batch.IsEmpty);
            batch.InsertBatch([
                (Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(0.5f)), 8L),
                (Aabb3D.FromCenterHalfExtents(new Vector3(4f), new Vector3(0.5f)), 9L),
            ]);
            Assert.Equal(2, batch.Count);
            Assert.False(batch.IsEmpty);
            Assert.Equal(1, batch.QuerySphere(new Vector3(4f), 0.25f, sphereHits));
            Assert.Equal([9L], sphereHits);

            // Any value type works: the values stay in managed memory beside the native index.
            using BvhTree3D<string> names = BvhTree3D<string>.Build([
                (Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(0.5f)), "first"),
                (Aabb3D.FromCenterHalfExtents(new Vector3(3f, 0f, 0f), new Vector3(0.5f)), "second"),
            ]);
            var named = new List<RayHit<string>>();
            Assert.Equal(2, names.RaycastAll(new Vector3(-2f, 0f, 0f), Vector3.UnitX, 100f, named));
            Assert.Equal(["first", "second"], named.Select(hit => hit.Value));
            BvhHandle third = names.Insert(
                Aabb3D.FromCenterHalfExtents(new Vector3(6f, 0f, 0f), new Vector3(0.5f)),
                "third"
            );
            Assert.True(names.Remove(third));
            var labels = new List<string>();
            Assert.Equal(0, names.QuerySphere(new Vector3(6f, 0f, 0f), 0.25f, labels));
            Assert.True(names.Raycast(new Vector3(-2f, 0f, 0f), Vector3.UnitX, 100f, out RayHit<string> named0));
            Assert.Equal("first", named0.Value);
            Assert.Equal("second", names.Nearest(new Vector3(5f, 0f, 0f))!.Value.Value);
            names.Clear();
            Assert.Equal(0, names.QueryAabb(Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(100f)), labels));
            Assert.Null(names.Nearest(Vector3.Zero));
        }
        finally
        {
            tree.Dispose();
        }

        Assert.Throws<ObjectDisposedException>(() => tree.Count);
    }
}
