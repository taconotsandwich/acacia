using System.Numerics;
using System.Runtime.InteropServices;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Argument validation + FFI round-trip tests for
/// <see cref="NavMesh.BakeTiled"/>. Behavioural correctness lives in the Rust
/// crate's bake_tiled integration suite; here we verify that the C# wrapper
/// dispatches to the native helpers, ferries inputs/outputs correctly, and
/// releases the iterator slab even on exceptions.
/// </summary>
public class NavMeshBakeTiledTests
{
    // -------------------------------------------------------------------
    // Argument validation (no native calls)
    // -------------------------------------------------------------------

    [Fact]
    public void BakeTiled_NullVertices_Throws()
    {
        Assert.Throws<ArgumentNullException>(() =>
            NavMesh.BakeTiled(null!, new uint[] { 0, 1, 2 }, NavMesh.DefaultBakeSettings, 32f));
    }

    [Fact]
    public void BakeTiled_NullIndices_Throws()
    {
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        Assert.Throws<ArgumentNullException>(() =>
            NavMesh.BakeTiled(verts, null!, NavMesh.DefaultBakeSettings, 32f));
    }

    [Fact]
    public void BakeTiled_EmptyVertices_Throws()
    {
        Assert.Throws<ArgumentException>(() =>
            NavMesh.BakeTiled(Array.Empty<Vector3>(), new uint[] { 0, 1, 2 }, NavMesh.DefaultBakeSettings, 32f));
    }

    [Fact]
    public void BakeTiled_EmptyIndices_Throws()
    {
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        Assert.Throws<ArgumentException>(() =>
            NavMesh.BakeTiled(verts, Array.Empty<uint>(), NavMesh.DefaultBakeSettings, 32f));
    }

    [Fact]
    public void BakeTiled_NonPositiveTileSize_Throws()
    {
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        var inds = new uint[] { 0, 1, 2 };
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh.BakeTiled(verts, inds, NavMesh.DefaultBakeSettings, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh.BakeTiled(verts, inds, NavMesh.DefaultBakeSettings, -1f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh.BakeTiled(verts, inds, NavMesh.DefaultBakeSettings, float.NaN));
    }

    [Fact]
    public void BakeTiled_InvalidVerticesAndIndices_ThrowBeforeNativeCall()
    {
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        var badVertex = new[] { Vector3.Zero, new Vector3(float.NaN, 0f, 0f), Vector3.UnitZ };

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh.BakeTiled(badVertex, new uint[] { 0, 1, 2 }, NavMesh.DefaultBakeSettings, 32f));
        Assert.Throws<ArgumentException>(() =>
            NavMesh.BakeTiled(verts, new uint[] { 0, 1 }, NavMesh.DefaultBakeSettings, 32f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh.BakeTiled(verts, new uint[] { 0, 1, 99 }, NavMesh.DefaultBakeSettings, 32f));
    }

    [Fact]
    public void BakeTiled_InvalidSettings_ThrowBeforeNativeCall()
    {
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        var inds = new uint[] { 0, 1, 2 };

        var badCellSize = NavMesh.DefaultBakeSettings;
        badCellSize.CellSize = 0f;
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.BakeTiled(verts, inds, badCellSize, 32f));

        var badCellHeight = NavMesh.DefaultBakeSettings;
        badCellHeight.CellHeight = float.NaN;
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.BakeTiled(verts, inds, badCellHeight, 32f));

        var badVertsPerPoly = NavMesh.DefaultBakeSettings;
        badVertsPerPoly.MaxVertsPerPoly = 7;
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.BakeTiled(verts, inds, badVertsPerPoly, 32f));

        var badTwoSided = NavMesh.DefaultBakeSettings;
        badTwoSided.TwoSidedSurfaces = 2;
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.BakeTiled(verts, inds, badTwoSided, 32f));
    }

    [Fact]
    public void DefaultBakeSettings_HasExpectedShape()
    {
        var s = NavMesh.DefaultBakeSettings;
        Assert.Equal(0.3f, s.CellSize);
        Assert.Equal(0.2f, s.CellHeight);
        Assert.Equal(8u, s.MinRegionArea);
        Assert.Equal(20u, s.MergeRegionArea);
        Assert.Equal(6, s.MaxVertsPerPoly);
        Assert.Equal(0, s.TwoSidedSurfaces);
    }

    [Fact]
    public void FfiNavMeshBakeSettings_LayoutIs40Bytes()
    {
        Assert.Equal(40, Marshal.SizeOf<FfiNavMeshBakeSettings>());
    }

    [Fact]
    public void NavMesh_ExposesBakeTiledMethod()
    {
        // Disambiguate the flat (Vector3[], uint[]) overload from the newer
        // builder overload added alongside this file's BakeTiled_Builder tests.
        var method = typeof(NavMesh).GetMethod(
            "BakeTiled",
            new[]
            {
                typeof(Vector3[]),
                typeof(uint[]),
                typeof(FfiNavMeshBakeSettings),
                typeof(float),
                typeof(uint),
            });
        Assert.NotNull(method);
        Assert.True(method!.IsStatic);
        Assert.Equal(typeof(TiledNavMesh), method.ReturnType);
    }

    // -------------------------------------------------------------------
    // FFI round-trip (skipped when the native library is unavailable)
    // -------------------------------------------------------------------

    [Fact]
    public void BakeTiled_RoundTrip_ProducesUsableTiledMesh()
    {
        if (!TiledNavMeshFfiAvailability.IsAvailable) return;

        // A 64m x 64m quad of two upward-facing triangles. Coarser bake
        // settings than the global default so the test runs quickly.
        const float size = 64f;
        var verts = new[]
        {
            new Vector3(0f, 0f, 0f),
            new Vector3(size, 0f, 0f),
            new Vector3(size, 0f, size),
            new Vector3(0f, 0f, size),
        };
        var inds = new uint[] { 0, 2, 1, 0, 3, 2 };
        var settings = NavMesh.DefaultBakeSettings;
        settings.CellSize = 1.0f;
        settings.MinRegionArea = 4;
        settings.MergeRegionArea = 8;

        using var mesh = NavMesh.BakeTiled(verts, inds, settings, 32f);
        Assert.NotNull(mesh);

        // The mesh has tiles loaded and supports pathfinding across the
        // baked surface. A 64m diagonal traversal must produce a non-empty
        // path that crosses tile boundaries.
        bool ok = mesh.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(60f, 0f, 60f),
            out NavPath path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.NotEmpty(path.Waypoints);
        Assert.True(path.TotalLength > size * 0.9f);
    }

    /// <summary>
    /// Builder route through <see cref="NavMesh.BakeTiled(NavMeshBuilder, FfiNavMeshBakeSettings, float, uint)"/>
    /// must produce a mesh equivalent to the flat (Vector3[], uint[]) route
    /// when the staged input is a single bare surface. The two paths share
    /// the same registry on the FFI side, so the resulting mesh shape and
    /// path-length must agree.
    /// </summary>
    [Fact]
    public void BakeTiled_Builder_MatchesFlatBakeForSingleSurface()
    {
        if (!TiledNavMeshFfiAvailability.IsAvailable) return;

        const float size = 64f;
        var verts = new[]
        {
            new Vector3(0f, 0f, 0f),
            new Vector3(size, 0f, 0f),
            new Vector3(size, 0f, size),
            new Vector3(0f, 0f, size),
        };
        var inds = new uint[] { 0, 2, 1, 0, 3, 2 };
        var settings = NavMesh.DefaultBakeSettings;
        settings.CellSize = 1.0f;
        settings.MinRegionArea = 4;
        settings.MergeRegionArea = 8;

        using var flatMesh = NavMesh.BakeTiled(verts, inds, settings, 32f);
        using var builder = new NavMeshBuilder();
        builder.AddSurface(verts.AsSpan(), inds.AsSpan());
        using var builderMesh = NavMesh.BakeTiled(builder, settings, 32f);

        bool flatOk = flatMesh.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(60f, 0f, 60f),
            out NavPath flatPath);
        bool builderOk = builderMesh.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(60f, 0f, 60f),
            out NavPath builderPath);
        Assert.True(flatOk);
        Assert.True(builderOk);
        // Both paths must reach the destination with comparable lengths
        // (allow a small relative tolerance for funnel smoothing variance).
        Assert.True(Math.Abs(flatPath.TotalLength - builderPath.TotalLength)
                    / Math.Max(flatPath.TotalLength, 1e-3f) < 0.05f);
    }
}
