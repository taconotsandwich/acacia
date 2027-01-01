using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Collections;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Wrapper-level tests for <see cref="SpatialMap3D{T}"/>. End-to-end FFI behavior is exercised
/// by the cross-crate Phase 9 integration suite. Tests here cover layout, marshaling, argument
/// validation, and dispose semantics that do not require the native library to be loaded.
/// </summary>
public class CollectionsSpatialMapTests
{
    [Fact]
    public void SpatialHandleLayout_MatchesFfiHandle()
    {
        Assert.Equal(Marshal.SizeOf<FfiSpatialHandle>(), Unsafe.SizeOf<SpatialHandle>());
        // Round-trip through Unsafe.As to prove the fields land in the same byte positions.
        var handle = new SpatialHandle(0xAABBCCDD, 0x11223344);
        FfiSpatialHandle ffi = Unsafe.As<SpatialHandle, FfiSpatialHandle>(ref handle);
        Assert.Equal(0xAABBCCDDu, ffi.Index);
        Assert.Equal(0x11223344u, ffi.Generation);
    }

    [Fact]
    public void BvhHandleLayout_MatchesFfiHandle()
    {
        Assert.Equal(Marshal.SizeOf<FfiBvhHandle>(), Unsafe.SizeOf<BvhHandle>());
        var handle = new BvhHandle(0xDEADBEEF, 0xBADC0FFE);
        FfiBvhHandle ffi = Unsafe.As<BvhHandle, FfiBvhHandle>(ref handle);
        Assert.Equal(0xDEADBEEFu, ffi.Index);
        Assert.Equal(0xBADC0FFEu, ffi.Generation);
    }

    [Fact]
    public void Aabb3DLayout_MatchesFfiAabb3D()
    {
        Assert.Equal(Marshal.SizeOf<FfiAabb3D>(), Unsafe.SizeOf<Aabb3D>());
        var aabb = Aabb3D.FromMinMax(new Vector3(1f, 2f, 3f), new Vector3(4f, 5f, 6f));
        FfiAabb3D ffi = Unsafe.As<Aabb3D, FfiAabb3D>(ref aabb);
        Assert.Equal(1f, ffi.Min.X);
        Assert.Equal(2f, ffi.Min.Y);
        Assert.Equal(3f, ffi.Min.Z);
        Assert.Equal(4f, ffi.Max.X);
        Assert.Equal(5f, ffi.Max.Y);
        Assert.Equal(6f, ffi.Max.Z);
    }

    [Fact]
    public void SpatialHandle_Equality()
    {
        var a = new SpatialHandle(1, 2);
        var b = new SpatialHandle(1, 2);
        var c = new SpatialHandle(1, 3);
        var d = new SpatialHandle(2, 2);

        Assert.Equal(a, b);
        Assert.True(a == b);
        Assert.NotEqual(a, c);
        Assert.True(a != c);
        Assert.NotEqual(a, d);
        Assert.Equal(a.GetHashCode(), b.GetHashCode());
    }

    [Fact]
    public void Aabb3D_HelpersProduceExpectedGeometry()
    {
        var box = Aabb3D.FromCenterHalfExtents(new Vector3(1f, 2f, 3f), new Vector3(0.5f));
        Assert.Equal(new Vector3(0.5f, 1.5f, 2.5f), box.Min);
        Assert.Equal(new Vector3(1.5f, 2.5f, 3.5f), box.Max);
        Assert.Equal(new Vector3(1f, 2f, 3f), box.Center);
        Assert.Equal(new Vector3(1f, 1f, 1f), box.Size);
        Assert.Equal(new Vector3(0.5f, 0.5f, 0.5f), box.HalfExtents);
    }

    [Fact]
    public void Aabb3D_RejectsInvalidGeometry()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Aabb3D.FromMinMax(new Vector3(float.NaN, 0f, 0f), Vector3.One)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(1f, float.NaN, 1f))
        );

        var unit = Aabb3D.FromMinMax(Vector3.Zero, Vector3.One);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            unit.ContainsPoint(new Vector3(0f, float.PositiveInfinity, 0f))
        );
    }

    [Fact]
    public void Aabb3D_ContainsPoint_InclusiveOfFaces()
    {
        var unit = Aabb3D.FromMinMax(Vector3.Zero, Vector3.One);
        Assert.True(unit.ContainsPoint(new Vector3(0.5f)));
        Assert.True(unit.ContainsPoint(Vector3.Zero));
        Assert.True(unit.ContainsPoint(Vector3.One));
        Assert.False(unit.ContainsPoint(new Vector3(-0.01f, 0.5f, 0.5f)));
        Assert.False(unit.ContainsPoint(new Vector3(0.5f, 1.01f, 0.5f)));
    }

    [Fact]
    public void Aabb3D_Intersects_TouchingAndDisjoint()
    {
        var a = Aabb3D.FromMinMax(Vector3.Zero, Vector3.One);
        var touching = Aabb3D.FromMinMax(new Vector3(1f, 0f, 0f), new Vector3(2f, 1f, 1f));
        var disjoint = Aabb3D.FromMinMax(new Vector3(2f, 0f, 0f), new Vector3(3f, 1f, 1f));
        var nested = Aabb3D.FromMinMax(new Vector3(0.2f), new Vector3(0.8f));

        Assert.True(a.Intersects(touching));
        Assert.False(a.Intersects(disjoint));
        Assert.True(a.Intersects(nested));
        Assert.True(a.Intersects(a));
    }

    [Fact]
    public void Aabb3D_FfiReinterpretMatchesManualCopy()
    {
        var aabb = Aabb3D.FromMinMax(new Vector3(-1f, -2f, -3f), new Vector3(4f, 5f, 6f));
        FfiAabb3D ffi = aabb.AsFfi();
        Assert.Equal(-1f, ffi.Min.X);
        Assert.Equal(-2f, ffi.Min.Y);
        Assert.Equal(-3f, ffi.Min.Z);
        Assert.Equal(4f, ffi.Max.X);
        Assert.Equal(5f, ffi.Max.Y);
        Assert.Equal(6f, ffi.Max.Z);
    }

    [Fact]
    public void Config_DefaultsMatchRustAndRefusesBadSubdivision()
    {
        var config = new SpatialMapConfig3D();
        Assert.Equal(new Vector3(-1024f), config.Bounds.Min);
        Assert.Equal(new Vector3(1024f), config.Bounds.Max);
        Assert.Equal(16, config.MaxLeafElements);
        Assert.Equal(8, config.MaxDepth);

        Assert.Throws<ArgumentOutOfRangeException>(() => config.MaxLeafElements = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => config.MaxLeafElements = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => config.MaxDepth = -1);
        config.MaxLeafElements = 1;
        config.MaxDepth = 0;
        Assert.Equal(1, config.MaxLeafElements);
        Assert.Equal(0, config.MaxDepth);
    }

    [Fact]
    public void Config2D_DefaultsMatchRustAndRefusesBadSubdivision()
    {
        var config = new SpatialMapConfig2D();
        Assert.Equal(new Vector2(-1024f), config.Bounds.Min);
        Assert.Equal(new Vector2(1024f), config.Bounds.Max);
        Assert.Equal(16, config.MaxLeafElements);
        Assert.Equal(8, config.MaxDepth);

        Assert.Throws<ArgumentOutOfRangeException>(() => config.MaxLeafElements = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => config.MaxDepth = -1);
        config.MaxLeafElements = 1;
        config.MaxDepth = 0;
        Assert.Equal(1, config.MaxLeafElements);
        Assert.Equal(0, config.MaxDepth);
    }

    [Fact]
    public void RectLayout_MatchesFfiRectCorners()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiRect>());
        FfiRect ffi = new Rect(1f, 2f, 3f, 4f).AsFfi();
        Assert.Equal((1f, 2f, 4f, 6f), (ffi.Min.X, ffi.Min.Y, ffi.Max.X, ffi.Max.Y));
    }

    [Fact]
    public void Config_LeftUnsetHoldsTheDefaults()
    {
        SpatialMapConfig3D box = default;
        SpatialMapConfig2D rect = default;
        Assert.Equal(new Vector3(1024f), box.Bounds.Max);
        Assert.Equal((16, 8), (box.MaxLeafElements, box.MaxDepth));
        Assert.Equal(new Vector2(1024f), rect.Bounds.Max);
        Assert.Equal((16, 8), (rect.MaxLeafElements, rect.MaxDepth));
    }

    [Fact]
    public void PointRayAndNearest_RejectInvalidInputsBeforeNativeCall()
    {
        var map = SpatialMap3D<int>.WrapBorrowed(123UL);
        var plane = SpatialMap2D<int>.WrapBorrowed(123UL);
        var notFinite = new Vector3(float.NaN, 0f, 0f);
        var notFinite2D = new Vector2(0f, float.NaN);

        Assert.Throws<ArgumentOutOfRangeException>(() => map.QueryPoint(notFinite, new int[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.QueryPoint(notFinite, new List<int>()));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.Nearest(notFinite));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.Raycast(notFinite, Vector3.UnitX, 1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.Raycast(Vector3.Zero, Vector3.Zero, 1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.Raycast(Vector3.Zero, Vector3.UnitX, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => plane.QueryPoint(notFinite2D, new int[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() => plane.QueryPoint(notFinite2D, new List<int>()));
        Assert.Throws<ArgumentOutOfRangeException>(() => plane.Nearest(notFinite2D));
        Assert.Throws<ArgumentOutOfRangeException>(() => plane.Raycast(notFinite2D, Vector2.UnitX, 1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => plane.Raycast(Vector2.Zero, Vector2.Zero, 1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            plane.Raycast(Vector2.Zero, Vector2.UnitX, float.PositiveInfinity, out _)
        );
    }

    [Fact]
    public void QueryCircle_RejectsInvalidInputsBeforeNativeCall()
    {
        var map = SpatialMap2D<int>.WrapBorrowed(123UL);

        Assert.Throws<ArgumentOutOfRangeException>(() => map.QueryCircle(new Vector2(float.NaN, 0f), 1f, new int[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.QueryCircle(Vector2.Zero, -0.01f, new List<int>()));
    }

    [Fact]
    public void QueryFrustum_RejectsPlanesThatAreNotFiniteBeforeNativeCall()
    {
        var map = SpatialMap3D<int>.WrapBorrowed(123UL);
        var inside = new Plane(Vector3.UnitX, 1f);
        var broken = new Frustum(inside, inside, inside, inside, inside, new Plane(Vector3.UnitZ, float.NaN));
        var tilted = new Frustum(
            new Plane(new Vector3(float.PositiveInfinity, 0f, 0f), 1f),
            inside,
            inside,
            inside,
            inside,
            inside
        );

        Assert.Throws<ArgumentOutOfRangeException>(() => map.QueryFrustum(broken, new int[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.QueryFrustum(tilted, new List<int>()));
    }

    [Fact]
    public void QuerySphere_RejectsInvalidInputsBeforeNativeCall()
    {
        var map = SpatialMap3D<int>.WrapBorrowed(123UL);
        int[] results = new int[1];

        Assert.Throws<ArgumentOutOfRangeException>(() => map.QuerySphere(new Vector3(float.NaN, 0f, 0f), 1f, results));
        Assert.Throws<ArgumentOutOfRangeException>(() => map.QuerySphere(Vector3.Zero, -0.01f, Array.Empty<int>()));
    }

    [Fact]
    public void ValueTable_ReusesTheIdOfARemovedValue()
    {
        var table = new ValueTable<string>();
        ulong a = table.Add("a");
        ulong b = table.Add("b");
        Assert.NotEqual(a, b);
        Assert.Equal("b", table.Get(b));
        Assert.Equal("a", table.Take(a));
        ulong c = table.Add("c");
        Assert.Equal(a, c);
        Assert.Equal("c", table.Get(c));
        Assert.Equal("b", table.Lookup(b));

        table.Clear();
        Assert.Equal(0UL, table.Add("d"));
    }

    /// <summary>
    /// End-to-end FFI round trip. Skipped in <c>dotnet test</c> (no native symbols hosted in the
    /// test process); exercised in the Phase 9 cross-crate integration suite.
    /// </summary>
    [Fact]
    public void RoundTrip_InsertQueryDispose()
    {
        if (!CollectionsFfiAvailability.SpatialMapIsAvailable)
            return;

        var config = new SpatialMapConfig3D
        {
            Bounds = Aabb3D.FromMinMax(new Vector3(-10f), new Vector3(10f)),
            MaxLeafElements = 2,
            MaxDepth = 3,
        };
        var map = new SpatialMap3D<long>(config);
        try
        {
            Assert.True(map.IsEmpty);
            var unit = new Vector3(0.5f);
            SpatialHandle h1 = map.Insert(Aabb3D.FromCenterHalfExtents(new Vector3(0f), unit), 1);
            SpatialHandle h2 = map.Insert(Aabb3D.FromCenterHalfExtents(new Vector3(5f), unit), 2);
            SpatialHandle h3 = map.Insert(Aabb3D.FromCenterHalfExtents(new Vector3(-5f), unit), 3);
            Assert.Equal(3, map.Count);
            Assert.NotEqual(h1, h2);
            Assert.NotEqual(h2, h3);

            Span<long> hits = stackalloc long[8];
            int n = map.QueryAabb(Aabb3D.FromCenterHalfExtents(new Vector3(0f), new Vector3(1f)), hits);
            Assert.Equal(1, n);
            Assert.Equal(1L, hits[0]);

            // A span too short for every match fills up and still learns the total.
            Aabb3D everything = Aabb3D.FromMinMax(new Vector3(-10f), new Vector3(10f));
            Span<long> two = stackalloc long[2];
            Assert.Equal(3, map.QueryAabb(everything, two));
            Assert.Equal(3, map.QuerySphere(Vector3.Zero, 10f, two));

            // A list is cleared and grown to hold every match.
            var all = new List<long> { 99L };
            Assert.Equal(3, map.QueryAabb(everything, all));
            Assert.Equal([1L, 2L, 3L], all.Order());
            Assert.Equal(1, map.QuerySphere(new Vector3(5f), 0.25f, all));
            Assert.Equal([2L], all);

            Assert.True(map.Remove(h2));
            Assert.Equal(2, map.Count);
            Assert.False(map.IsEmpty);

            // A batch lands whole, and a frustum finds only what lies inside it.
            map.InsertBatch([
                (Aabb3D.FromCenterHalfExtents(new Vector3(8f), unit), 4L),
                (Aabb3D.FromCenterHalfExtents(new Vector3(2f), unit), 5L),
            ]);
            Assert.Equal(4, map.Count);
            var inside = new Frustum(
                new Plane(Vector3.UnitX, 3f),
                new Plane(-Vector3.UnitX, 3f),
                new Plane(Vector3.UnitY, 3f),
                new Plane(-Vector3.UnitY, 3f),
                new Plane(Vector3.UnitZ, 3f),
                new Plane(-Vector3.UnitZ, 3f)
            );
            var framed = new List<long>();
            Assert.Equal(2, map.QueryFrustum(inside, framed));
            Assert.Equal([1L, 5L], framed.Order());
            Span<long> first = stackalloc long[1];
            Assert.Equal(2, map.QueryFrustum(inside, first));

            using var built = SpatialMap3D<long>.Build(
                config,
                [(Aabb3D.FromCenterHalfExtents(Vector3.Zero, unit), 7L)]
            );
            Assert.Equal(1, built.Count);
            Assert.Equal(1, built.QueryFrustum(inside, framed));
            Assert.Equal([7L], framed);

            // Any value type works: the values stay in managed memory beside the native index.
            using var names = new SpatialMap3D<string>(config);
            SpatialHandle origin = names.Insert(Aabb3D.FromCenterHalfExtents(Vector3.Zero, unit), "origin");
            names.InsertBatch([(Aabb3D.FromCenterHalfExtents(new Vector3(5f), unit), "far")]);
            var found = new List<string>();
            Assert.Equal(1, names.QuerySphere(Vector3.Zero, 0.25f, found));
            Assert.Equal(["origin"], found);
            Assert.True(names.Remove(origin));
            Assert.False(names.Remove(origin));
            names.Insert(Aabb3D.FromCenterHalfExtents(new Vector3(-5f), unit), "near");
            SpatialHandle kept = names.Insert(Aabb3D.FromCenterHalfExtents(new Vector3(9f), unit), "kept");
            names.Rebuild();
            Assert.False(names.Remove(default));
            Assert.True(names.Remove(kept));
            Assert.Equal(2, names.QueryAabb(everything, found));
            Assert.Equal(["far", "near"], found.Order());
            Assert.Equal(1, names.QueryPoint(new Vector3(5.25f), found));
            Assert.Equal(["far"], found);
            Assert.True(names.Raycast(new Vector3(-10f, -5f, -5f), Vector3.UnitX, 20f, out RayHit<string> hit));
            Assert.Equal(("near", 4.5f), (hit.Value, hit.Distance));
            Assert.False(names.Raycast(new Vector3(-10f, -5f, -5f), -Vector3.UnitX, 20f, out hit));
            NearestResult3D<string> closest = names.Nearest(new Vector3(5f, 5f, 8f))!.Value;
            Assert.Equal(
                ("far", new Vector3(5f, 5f, 5.5f), 6.25f),
                (closest.Value, closest.Position, closest.DistanceSq)
            );
            names.Clear();
            Assert.True(names.IsEmpty);
            Assert.Equal(0, names.QueryAabb(everything, found));
            Assert.Null(names.Nearest(Vector3.Zero));

            var config2D = new SpatialMapConfig2D
            {
                Bounds = Rect.FromMinMax(new Vector2(-10f), new Vector2(10f)),
                MaxLeafElements = 2,
                MaxDepth = 3,
            };
            var half = new Vector2(0.5f);
            using var plane = new SpatialMap2D<string>(config2D);
            Assert.True(plane.IsEmpty);
            SpatialHandle a = plane.Insert(Rect.FromCenterHalfExtents(Vector2.Zero, half), "a");
            plane.InsertBatch([
                (Rect.FromCenterHalfExtents(new Vector2(0.5f, 0f), half), "b"),
                (Rect.FromCenterHalfExtents(new Vector2(5f), half), "c"),
            ]);
            Assert.Equal(3, plane.Count);
            Span<string> slot = new string[1];
            Assert.Equal(2, plane.QueryRect(Rect.FromCenterHalfExtents(Vector2.Zero, half), slot));
            var inPlane = new List<string>();
            Assert.Equal(2, plane.QueryRect(Rect.FromCenterHalfExtents(Vector2.Zero, half), inPlane));
            Assert.Equal(["a", "b"], inPlane.Order());
            Assert.Equal(1, plane.QueryCircle(new Vector2(5f), 0.25f, inPlane));
            Assert.Equal(["c"], inPlane);
            Assert.True(plane.Update(a, Rect.FromCenterHalfExtents(new Vector2(-5f), half)));
            Assert.Equal(1, plane.QueryCircle(new Vector2(-5f), 0.25f, slot));
            Assert.Equal("a", slot[0]);
            Assert.True(plane.Remove(a));
            Assert.False(plane.Remove(a));
            Assert.False(plane.Update(a, Rect.FromCenterHalfExtents(Vector2.Zero, half)));
            plane.Rebuild();
            Assert.Equal(2, plane.Count);
            Assert.Equal(1, plane.QueryPoint(new Vector2(5.25f), inPlane));
            Assert.Equal(["c"], inPlane);
            Assert.Equal(0, plane.QueryPoint(new Vector2(-9f), slot));
            Assert.True(plane.Raycast(new Vector2(5f, 0f), Vector2.UnitY, 10f, out RayHit<string> planeHit));
            Assert.Equal(("c", 4.5f), (planeHit.Value, planeHit.Distance));
            NearestResult2D<string> planeClosest = plane.Nearest(new Vector2(5f, 8f))!.Value;
            Assert.Equal(
                ("c", new Vector2(5f, 5.5f), 6.25f),
                (planeClosest.Value, planeClosest.Position, planeClosest.DistanceSq)
            );
            using var builtPlane = SpatialMap2D<string>.Build(
                config2D,
                [(Rect.FromCenterHalfExtents(Vector2.Zero, half), "d")]
            );
            Assert.Equal(1, builtPlane.QueryCircle(Vector2.Zero, 1f, inPlane));
            Assert.Equal(["d"], inPlane);
            plane.Clear();
            Assert.True(plane.IsEmpty);
            Assert.Throws<InvalidOperationException>(() => plane.Insert(new Rect(0f, 0f, -1f, 1f), "inverted"));
            Assert.Equal(0, plane.Count);
        }
        finally
        {
            map.Dispose();
        }

        Assert.Throws<ObjectDisposedException>(() => map.Count);
    }
}
