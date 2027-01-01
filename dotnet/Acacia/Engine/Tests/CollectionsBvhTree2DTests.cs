using System.Numerics;
using Acacia.Engine.Collections;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>Wrapper-level tests for <see cref="BvhTree2D{T}"/>, with a native round trip when it is hosted.</summary>
public class CollectionsBvhTree2DTests
{
    [Fact]
    public void QueryCircle_RejectsInvalidInputsBeforeNativeCall()
    {
        var tree = BvhTree2D<int>.WrapBorrowed(123UL);

        Assert.Throws<ArgumentOutOfRangeException>(() => tree.QueryCircle(new Vector2(float.NaN, 0f), 1f, new int[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.QueryCircle(Vector2.Zero, -0.01f, new List<int>()));
    }

    [Fact]
    public void Raycast_RejectsInvalidInputsBeforeNativeCall()
    {
        var tree = BvhTree2D<int>.WrapBorrowed(123UL);
        var results = new RayHit<int>[1];

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tree.RaycastAll(new Vector2(float.NaN, 0f), Vector2.UnitX, 1f, results)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.RaycastAll(Vector2.Zero, Vector2.Zero, 1f, results));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tree.RaycastAll(Vector2.Zero, Vector2.UnitX, 0f, new List<RayHit<int>>())
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Raycast(Vector2.Zero, Vector2.UnitX, float.NaN, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Raycast(Vector2.Zero, Vector2.Zero, 1f, out _));
    }

    [Fact]
    public void PointAndNearest_RejectPointsThatAreNotFiniteBeforeNativeCall()
    {
        var tree = BvhTree2D<int>.WrapBorrowed(123UL);
        var point = new Vector2(0f, float.PositiveInfinity);

        Assert.Throws<ArgumentOutOfRangeException>(() => tree.QueryPoint(point, new int[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.QueryPoint(point, new List<int>()));
        Assert.Throws<ArgumentOutOfRangeException>(() => tree.Nearest(point));
    }

    /// <summary>End-to-end FFI round trip. Skipped when native symbols aren't hosted.</summary>
    [Fact]
    public void RoundTrip_BuildQueryRaycastDispose()
    {
        if (!CollectionsFfiAvailability.BvhTreeIsAvailable)
            return;

        var half = new Vector2(0.5f);
        var tree = BvhTree2D<string>.Build([
            (Rect.FromCenterHalfExtents(Vector2.Zero, half), "a"),
            (Rect.FromCenterHalfExtents(new Vector2(3f, 0f), half), "b"),
            (Rect.FromCenterHalfExtents(new Vector2(6f, 0f), half), "c"),
        ]);
        try
        {
            Assert.Equal(3, tree.Count);
            Assert.False(tree.IsEmpty);

            Span<string> one = new string[1];
            Assert.Equal(1, tree.QueryRect(Rect.FromCenterHalfExtents(new Vector2(3f, 0f), new Vector2(1f)), one));
            Assert.Equal("b", one[0]);
            var overlaps = new List<string> { "stale" };
            Rect everything = Rect.FromCenterHalfExtents(new Vector2(3f, 0f), new Vector2(10f));
            Assert.Equal(3, tree.QueryRect(everything, overlaps));
            Assert.Equal(["a", "b", "c"], overlaps.Order());
            Assert.Equal(3, tree.QueryRect(everything, Span<string>.Empty));

            var circle = new List<string>();
            Assert.Equal(2, tree.QueryCircle(new Vector2(1.5f, 0f), 1.25f, circle));
            Assert.Equal(["a", "b"], circle.Order());
            Assert.Equal(2, tree.QueryCircle(new Vector2(1.5f, 0f), 1.25f, one));

            var hits = new List<RayHit<string>> { new("stale", 0f) };
            Assert.Equal(3, tree.RaycastAll(new Vector2(-2f, 0f), Vector2.UnitX, 100f, hits));
            Assert.Equal(["a", "b", "c"], hits.Select(hit => hit.Value));
            Assert.Equal([1.5f, 4.5f, 7.5f], hits.Select(hit => hit.Distance));
            Span<RayHit<string>> nearestHit = new RayHit<string>[1];
            Assert.Equal(3, tree.RaycastAll(new Vector2(-2f, 0f), Vector2.UnitX, 100f, nearestHit));
            Assert.Equal("a", nearestHit[0].Value);

            Assert.True(tree.Raycast(new Vector2(10f, 0f), -Vector2.UnitX, 100f, out RayHit<string> first));
            Assert.Equal(("c", 3.5f), (first.Value, first.Distance));
            Assert.False(tree.Raycast(new Vector2(10f, 0f), Vector2.UnitY, 100f, out _));

            Assert.Equal(1, tree.QueryPoint(new Vector2(3.25f, 0f), one));
            Assert.Equal("b", one[0]);
            var atPoint = new List<string> { "stale" };
            Assert.Equal(0, tree.QueryPoint(new Vector2(1.5f, 0f), atPoint));
            Assert.Empty(atPoint);

            NearestResult2D<string> closest = tree.Nearest(new Vector2(3f, 4f))!.Value;
            Assert.Equal(("b", new Vector2(3f, 0.5f), 12.25f), (closest.Value, closest.Position, closest.DistanceSq));

            BvhHandle d = tree.Insert(Rect.FromCenterHalfExtents(new Vector2(9f, 0f), half), "d");
            Assert.Equal(4, tree.Count);
            Assert.True(tree.Update(d, Rect.FromCenterHalfExtents(new Vector2(20f, 0f), half)));
            Assert.Equal(0, tree.QueryCircle(new Vector2(9f, 0f), 0.25f, circle));
            Assert.Equal(1, tree.QueryPoint(new Vector2(20f, 0f), atPoint));
            Assert.Equal(["d"], atPoint);
            Assert.True(tree.Remove(d));
            Assert.False(tree.Remove(d));
            Assert.False(tree.Update(d, Rect.FromCenterHalfExtents(Vector2.Zero, half)));
            Assert.False(tree.Remove(default));
            Assert.Equal(3, tree.Count);

            tree.InsertBatch([
                (Rect.FromCenterHalfExtents(new Vector2(30f), half), "e"),
                (Rect.FromCenterHalfExtents(new Vector2(31f), half), "f"),
            ]);
            Assert.Equal(5, tree.Count);
            BvhHandle kept = tree.Insert(Rect.FromCenterHalfExtents(new Vector2(40f), half), "kept");
            tree.Rebuild();
            Assert.True(tree.Update(kept, Rect.FromCenterHalfExtents(new Vector2(41f), half)));
            Assert.Equal(2, tree.QueryCircle(new Vector2(30.5f), 0.1f, circle));
            Assert.Equal(["e", "f"], circle.Order());
            Assert.Throws<InvalidOperationException>(() => tree.Insert(new Rect(0f, 0f, -1f, 1f), "inverted"));

            tree.Clear();
            Assert.True(tree.IsEmpty);
            Assert.Null(tree.Nearest(Vector2.Zero));
            tree.Insert(Rect.FromCenterHalfExtents(Vector2.Zero, half), "after");
            Assert.False(tree.Remove(kept));
        }
        finally
        {
            tree.Dispose();
        }

        Assert.Throws<ObjectDisposedException>(() => tree.Count);
    }
}
