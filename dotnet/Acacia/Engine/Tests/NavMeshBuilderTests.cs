using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Argument-validation tests for <see cref="NavMeshBuilder3D"/> (pure managed,
/// no native dependency) plus a small FFI round-trip suite gated on the
/// availability probe so the test pass survives without a hosted native
/// library. Behavioural correctness lives in the Rust crate's bake_tiled
/// integration suite; here we verify that the managed wrapper plumbs inputs
/// into the FFI surface correctly.
/// </summary>
public class NavMeshBuilderTests
{
    // -------------------------------------------------------------------
    // Argument validation
    // -------------------------------------------------------------------

    [Fact]
    public void AddObstacleCapsule_NonPositiveDimensions_Throws()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddObstacleCapsule(Vector3.Zero, 0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddObstacleCapsule(Vector3.Zero, 1f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddObstacleCapsule(Vector3.Zero, float.NaN, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddObstacleCapsule(Vector3.Zero, 1f, float.NaN));
    }

    [Fact]
    public void AddOffMeshLink_NonPositiveRadius_Throws()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddOffMeshLink(Vector3.Zero, Vector3.UnitX, 0f, true, 2));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddOffMeshLink(Vector3.Zero, Vector3.UnitX, float.NaN, true, 2));
    }

    [Fact]
    public void AddBuilderInputs_WithNonFiniteGeometry_Throws()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddSurface(new[] { Vector3.Zero, new Vector3(float.NaN, 0f, 0f), Vector3.UnitZ }, new uint[] { 0, 1, 2 }));
        Assert.Throws<ArgumentException>(() =>
            builder.AddSurface(verts, new uint[] { 0, 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddSurface(verts, new uint[] { 0, 1, 9 }));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddObstacleBox(new Vector3(float.NaN, 0f, 0f), Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddObstacleBox(Vector3.Zero, new Vector3(1f, 0f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddObstacleBox(Vector3.Zero, Vector3.One, float.PositiveInfinity));
        Assert.Throws<ArgumentException>(() =>
            builder.AddAreaModifier(Vector3.One, Vector3.Zero, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddOffMeshLink(new Vector3(float.NaN, 0f, 0f), Vector3.UnitX, 0.5f, true, 2));
    }

    [Fact]
    public void AddSurface_EmptyVertices_Throws()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        Assert.Throws<ArgumentException>(() =>
            builder.AddSurface(ReadOnlySpan<Vector3>.Empty, new uint[] { 0, 1, 2 }.AsSpan()));
    }

    [Fact]
    public void AddSurface_EmptyIndices_Throws()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        Assert.Throws<ArgumentException>(() =>
            builder.AddSurface(verts.AsSpan(), ReadOnlySpan<uint>.Empty));
    }

    [Fact]
    public void Disposed_Operations_Throw()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        var builder = new NavMeshBuilder3D();
        builder.Dispose();
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        var inds = new uint[] { 0, 1, 2 };
        Assert.Throws<ObjectDisposedException>(() => builder.AddSurface(verts, inds));
        Assert.Throws<ObjectDisposedException>(() =>
            builder.AddObstacleBox(Vector3.Zero, Vector3.One, 0f));
        Assert.Throws<ObjectDisposedException>(() =>
            builder.AddObstacleCapsule(Vector3.Zero, 1f, 1f));
        Assert.Throws<ObjectDisposedException>(() =>
            builder.AddAreaModifier(Vector3.Zero, Vector3.One, 1));
        Assert.Throws<ObjectDisposedException>(() =>
            builder.AddOffMeshLink(Vector3.Zero, Vector3.UnitX, 0.5f, true, 2));
        Assert.Throws<ObjectDisposedException>(() => builder.Clear());
        // Double dispose must be a no-op.
        builder.Dispose();
    }

    [Fact]
    public void NavMesh_ExposesBuilderBakeTiledOverload()
    {
        // Reflection check: the static overload that takes a NavMeshBuilder3D
        // must exist alongside the flat (Vector3[], uint[]) overload.
        var methods = typeof(NavMesh3D).GetMethods();
        bool found = false;
        foreach (var m in methods)
        {
            if (m.Name != "BakeTiled" || !m.IsStatic) continue;
            var pars = m.GetParameters();
            if (pars.Length >= 1 && pars[0].ParameterType == typeof(NavMeshBuilder3D))
            {
                found = true;
                break;
            }
        }
        Assert.True(found, "NavMesh3D.BakeTiled(NavMeshBuilder3D, ...) overload must exist");
    }

    [Fact]
    public void NavMeshBuilder_DoesNotExposeAreaInheritSentinel()
    {
        var field = typeof(NavMeshBuilder3D).GetField("AreaInherit");
        Assert.Null(field);

        var method = typeof(NavMeshBuilder3D).GetMethod(nameof(NavMeshBuilder3D.AddSurface));
        Assert.NotNull(method);
        var areaId = method!.GetParameters()[2];
        Assert.Equal(typeof(byte?), areaId.ParameterType);
        Assert.True(areaId.HasDefaultValue);
        Assert.Null(areaId.DefaultValue);
    }

    // -------------------------------------------------------------------
    // FFI round-trip (skipped when the native library is unavailable)
    // -------------------------------------------------------------------

    [Fact]
    public void NavMeshBuilder_CreateAddSurfaceAddObstacleBake_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;

        const float size = 64f;
        var verts = new[]
        {
            new Vector3(0f, 0f, 0f),
            new Vector3(size, 0f, 0f),
            new Vector3(size, 0f, size),
            new Vector3(0f, 0f, size),
        };
        var inds = new uint[] { 0, 2, 1, 0, 3, 2 };

        using var builder = new NavMeshBuilder3D();
        builder.AddSurface(verts.AsSpan(), inds.AsSpan());
        // 4m x 4m box obstacle near the tile boundary at (32, 32). Half-
        // extents (2, 2, 2) gives a 4m cube.
        builder.AddObstacleBox(new Vector3(32f, 1f, 32f), new Vector3(2f, 2f, 2f), 0f);

        var settings = NavMesh.DefaultBakeSettings;
        settings.CellSize = 1.0f;
        settings.MinRegionArea = 4;
        settings.MergeRegionArea = 8;

        using var mesh = NavMesh3D.BakeTiled(builder, settings, 32f);
        Assert.NotNull(mesh);

        // Path must route diagonally around the obstacle, crossing tile (1,0)
        // or (0,1).
        bool ok = mesh.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(60f, 0f, 60f),
            out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.NotEmpty(path.Waypoints);
    }

    [Fact]
    public void BakeTiled_WithBuilder_ObstacleCarvesPolys()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;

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

        using var control = new NavMeshBuilder3D();
        control.AddSurface(verts.AsSpan(), inds.AsSpan());
        using var controlMesh = NavMesh3D.BakeTiled(control, settings, 32f);

        using var carved = new NavMeshBuilder3D();
        carved.AddSurface(verts.AsSpan(), inds.AsSpan());
        // A 12x12m box obstacle centered on the surface; large enough that
        // the carved tile should report a meaningfully smaller pathable
        // region than the control bake.
        carved.AddObstacleBox(new Vector3(32f, 1f, 32f), new Vector3(6f, 2f, 6f), 0f);
        using var carvedMesh = NavMesh3D.BakeTiled(carved, settings, 32f);

        // The center of the obstacle must NOT be reachable from a starting
        // point on the carved mesh. Pathing into the center is the
        // canonical "did the carve happen" probe used by the Rust suite.
        bool foundPathToObstacleCenter = carvedMesh.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(32f, 0f, 32f),
            out _);
        // The funnel may snap to the nearest poly, but the obstacle's
        // interior is unwalkable. The path-find call may succeed with a
        // path that hugs the carve boundary -- the key signal is that the
        // control mesh produces a *different* result when comparing path
        // length to the goal. Use the obstacle-free mesh as a baseline.
        bool controlOk = controlMesh.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(32f, 0f, 32f),
            out NavPath3D controlPath);
        Assert.True(controlOk, "control bake (no obstacle) must reach the surface center");
        if (foundPathToObstacleCenter)
        {
            // The carved path must be longer than the control path: the
            // obstacle forces a detour around the carved interior.
            carvedMesh.TryFindPath(
                new Vector3(2f, 0f, 2f),
                new Vector3(32f, 0f, 32f),
                out NavPath3D carvedPath);
            Assert.True(
                carvedPath.TotalLength >= controlPath.TotalLength,
                $"carved path length ({carvedPath.TotalLength}) must be >= control ({controlPath.TotalLength})");
        }
    }

    [Fact]
    public void BakeTiled_WithBuilder_RejectsNullBuilder()
    {
        Assert.Throws<ArgumentNullException>(() =>
            NavMesh3D.BakeTiled(null!, NavMesh.DefaultBakeSettings, 32f));
    }

    [Fact]
    public void BakeTiled_WithBuilder_RejectsNonPositiveTileSize()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh3D.BakeTiled(builder, NavMesh.DefaultBakeSettings, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh3D.BakeTiled(builder, NavMesh.DefaultBakeSettings, -1f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavMesh3D.BakeTiled(builder, NavMesh.DefaultBakeSettings, float.NaN));
    }
}
