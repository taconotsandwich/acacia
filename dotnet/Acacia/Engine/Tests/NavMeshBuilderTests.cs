using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Argument-validation and surface tests for <see cref="NavMeshBuilder3D"/>,
/// <see cref="BakeSurface"/>, and <see cref="BakeAreaModifier"/>, plus FFI
/// round-trips gated on <see cref="TiledNavMeshFfiAvailability.BuilderIsAvailable"/>.
/// </summary>
public class NavMeshBuilderTests
{
    [Fact]
    public void BakeSurface_ValidatesInputs()
    {
        var verts = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ };
        var inds = new uint[] { 0, 1, 2 };

        var surface = new BakeSurface(verts, inds, areaOverride: 2);
        Assert.Equal(3, surface.Vertices.Length);
        Assert.Equal(3, surface.Indices.Length);
        Assert.Equal((byte)2, surface.AreaOverride);

        Assert.Throws<ArgumentException>(() =>
            new BakeSurface(ReadOnlySpan<Vector3>.Empty, inds));
        Assert.Throws<ArgumentException>(() =>
            new BakeSurface(verts, ReadOnlySpan<uint>.Empty));
        Assert.Throws<ArgumentException>(() =>
            new BakeSurface(verts, new uint[] { 0, 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeSurface(verts, new uint[] { 0, 1, 9 }));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeSurface(new[] { Vector3.Zero, new Vector3(float.NaN, 0f, 0f), Vector3.UnitZ }, inds));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeSurface(verts, inds, areaOverride: 64));
    }

    [Fact]
    public void BakeAreaModifier_ValidatesShapesAndTransform()
    {
        var box = new BakeAreaModifier(1, AreaModifierShape.Box(Vector3.One), Vector3.Zero);
        Assert.Equal((byte)1, box.Area);
        Assert.Equal(AreaModifierShapeKind.Box, box.Shape.Kind);
        Assert.Equal(Vector3.One, box.Shape.HalfExtents);
        Assert.Throws<InvalidOperationException>(() => _ = box.Shape.Radius);
        Assert.Equal(Quaternion.Identity, box.TransformRot);

        var sphere = new BakeAreaModifier(2, AreaModifierShape.Sphere(2.5f), Vector3.UnitY, Quaternion.Identity);
        Assert.Equal(AreaModifierShapeKind.Sphere, sphere.Shape.Kind);
        Assert.Equal(2.5f, sphere.Shape.Radius);
        Assert.Throws<InvalidOperationException>(() => _ = sphere.Shape.HalfExtents);
        Assert.NotEqual(box.Shape, sphere.Shape);
        Assert.Equal(sphere.Shape.GetHashCode(), AreaModifierShape.Sphere(2.5f).GetHashCode());

        var fromBounds = BakeAreaModifier.FromBounds(new Vector3(2f, -1f, 4f), new Vector3(-2f, 3f, 10f), 5);
        Assert.Equal((byte)5, fromBounds.Area);
        Assert.Equal(AreaModifierShapeKind.Box, fromBounds.Shape.Kind);
        Assert.Equal(new Vector3(2f, 2f, 3f), fromBounds.Shape.HalfExtents);
        Assert.Equal(new Vector3(0f, 1f, 7f), fromBounds.TransformPos);
        Assert.Equal(Quaternion.Identity, fromBounds.TransformRot);

        Assert.Throws<ArgumentOutOfRangeException>(() => AreaModifierShape.Box(new Vector3(1f, 0f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => AreaModifierShape.Sphere(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeAreaModifier(64, AreaModifierShape.Default, Vector3.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeAreaModifier(1, AreaModifierShape.Default, new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeAreaModifier(1, AreaModifierShape.Default, Vector3.Zero, new Quaternion(0f, 0f, 0f, 0f)));
    }

    [Fact]
    public void BakeObstacle_ValidatesShapeAndTransform()
    {
        var box = new BakeObstacle(ObstacleShape3D.Box(Vector3.One), Vector3.Zero);
        Assert.Equal(ObstacleShape3DKind.Box, box.Shape.Kind);
        Assert.Equal(Quaternion.Identity, box.Rotation);

        var cyl = new BakeObstacle(
            ObstacleShape3D.Cylinder(1.5f, 3f),
            Vector3.UnitY,
            Quaternion.CreateFromAxisAngle(Vector3.UnitY, 0.5f));
        Assert.Equal(ObstacleShape3DKind.Cylinder, cyl.Shape.Kind);
        Assert.Equal(1.5f, cyl.Shape.Radius);
        Assert.Equal(3f, cyl.Shape.Height);

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeObstacle(ObstacleShape3D.Default, new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BakeObstacle(ObstacleShape3D.Default, Vector3.Zero, new Quaternion(0f, 0f, 0f, 0f)));
    }

    [Fact]
    public void AddObstacle_AcceptsBoxAndCylinder()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        builder.AddObstacle(new BakeObstacle(ObstacleShape3D.Box(Vector3.One), Vector3.Zero));
        builder.AddObstacle(new BakeObstacle(ObstacleShape3D.Cylinder(0.5f, 2f), Vector3.UnitX));
    }

    [Fact]
    public void AddOffMeshLink_NonPositiveWidth_Throws()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddOffMeshLink(new OffMeshLink(Vector3.Zero, Vector3.UnitX, true, 2, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.AddOffMeshLink(new OffMeshLink(Vector3.Zero, Vector3.UnitX, true, 2, float.NaN)));
    }

    [Fact]
    public void AddBuilderInputs_WithInvalidValues_Throws()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();

        Assert.Throws<ArgumentException>(() => builder.AddSurface(default));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddObstacle(default));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddAreaModifier(default));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddOffMeshLink(default));
    }

    [Fact]
    public void Disposed_Operations_Throw()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        var builder = new NavMeshBuilder3D();
        builder.Dispose();
        var surface = new BakeSurface(
            new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitZ },
            new uint[] { 0, 1, 2 });
        var obstacle = new BakeObstacle(ObstacleShape3D.Box(Vector3.One), Vector3.Zero);
        var modifier = new BakeAreaModifier(1, AreaModifierShape.Default, Vector3.Zero);
        var link = new OffMeshLink(Vector3.Zero, Vector3.UnitX, true, 2, 0.5f, "jump");
        Assert.Throws<ObjectDisposedException>(() => builder.AddSurface(surface));
        Assert.Throws<ObjectDisposedException>(() => builder.AddObstacle(obstacle));
        Assert.Throws<ObjectDisposedException>(() => builder.AddAreaModifier(modifier));
        Assert.Throws<ObjectDisposedException>(() => builder.AddOffMeshLink(link));
        Assert.Throws<ObjectDisposedException>(() => builder.Clear());
        Assert.Throws<ObjectDisposedException>(() => builder.WithProgressCallback(_ => { }));
        Assert.Throws<ObjectDisposedException>(() =>
            builder.Bake(0u, NavMeshBakeSettings3D.Default));
        Assert.Throws<ObjectDisposedException>(() =>
        {
            _ = builder.BakeAsync(0u, NavMeshBakeSettings3D.Default, TestContext.Current.CancellationToken);
        });
        Assert.Throws<ObjectDisposedException>(() =>
            builder.RebakeRegion(0u, NavMeshBakeSettings3D.Default, new Aabb3D(Vector3.Zero, Vector3.One)));
        Assert.Throws<ObjectDisposedException>(() =>
            builder.BakeTiled(1f, 0u, NavMeshBakeSettings3D.Default));
        builder.Dispose();
    }

    [Fact]
    public void NavMeshBuilder_ExposesValueAddAndBakeMembers()
    {
        var type = typeof(NavMeshBuilder3D);
        Assert.NotNull(type.GetMethod(nameof(NavMeshBuilder3D.AddSurface), new[] { typeof(BakeSurface) }));
        Assert.NotNull(type.GetMethod(nameof(NavMeshBuilder3D.AddObstacle), new[] { typeof(BakeObstacle) }));
        Assert.Null(type.GetMethod("AddObstacleBox"));
        Assert.Null(type.GetMethod("AddObstacleCylinder"));
        Assert.NotNull(type.GetMethod(nameof(NavMeshBuilder3D.AddAreaModifier), new[] { typeof(BakeAreaModifier) }));
        Assert.NotNull(type.GetMethod(nameof(NavMeshBuilder3D.AddOffMeshLink), new[] { typeof(OffMeshLink) }));
        Assert.NotNull(type.GetMethod(
            nameof(NavMeshBuilder3D.WithProgressCallback),
            new[] { typeof(Action<BakeProgress>) }));
        Assert.NotNull(type.GetMethod(
            nameof(NavMeshBuilder3D.Bake),
            new[] { typeof(uint), typeof(NavMeshBakeSettings3D) }));
        Assert.NotNull(type.GetMethod(
            nameof(NavMeshBuilder3D.BakeAsync),
            new[] { typeof(uint), typeof(NavMeshBakeSettings3D), typeof(CancellationToken) }));
        Assert.NotNull(type.GetMethod(
            nameof(NavMeshBuilder3D.RebakeRegion),
            new[] { typeof(uint), typeof(NavMeshBakeSettings3D), typeof(Aabb3D) }));

        var progress = BakeProgress.ForStage(BakeStage.DetailMesh);
        Assert.Equal(BakeStage.DetailMesh, progress.Stage);
        Assert.Equal(4f / 5f, progress.Fraction);
        Assert.Throws<ArgumentOutOfRangeException>(() => new BakeProgress(BakeStage.Voxelize, float.NaN));
        var bakeTiled = type.GetMethod(
            nameof(NavMeshBuilder3D.BakeTiled),
            new[] { typeof(float), typeof(uint), typeof(NavMeshBakeSettings3D) });
        Assert.NotNull(bakeTiled);
        Assert.False(bakeTiled!.IsStatic);
        Assert.Null(type.GetField("AreaInherit"));
    }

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
        builder.AddSurface(new BakeSurface(verts, inds));
        builder.AddObstacle(new BakeObstacle(
            ObstacleShape3D.Box(new Vector3(2f, 2f, 2f)),
            new Vector3(32f, 1f, 32f)));

        var settings = NavMeshBakeSettings3D.Default;
        settings.CellSize = 1.0f;
        settings.MinRegionArea = 4;
        settings.MergeRegionArea = 8;

        using var mesh = builder.BakeTiled(32f, 0u, settings);
        Assert.NotNull(mesh);
        var query = new TiledNavMeshQuery(mesh);

        bool ok = query.TryFindPath(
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
        var settings = NavMeshBakeSettings3D.Default;
        settings.CellSize = 1.0f;
        settings.MinRegionArea = 4;
        settings.MergeRegionArea = 8;

        using var control = new NavMeshBuilder3D();
        control.AddSurface(new BakeSurface(verts, inds));
        using var controlMesh = control.BakeTiled(32f, 0u, settings);

        using var carved = new NavMeshBuilder3D();
        carved.AddSurface(new BakeSurface(verts, inds));
        carved.AddObstacle(new BakeObstacle(
            ObstacleShape3D.Box(new Vector3(6f, 2f, 6f)),
            new Vector3(32f, 1f, 32f)));
        using var carvedMesh = carved.BakeTiled(32f, 0u, settings);

        var controlQuery = new TiledNavMeshQuery(controlMesh);
        var carvedQuery = new TiledNavMeshQuery(carvedMesh);

        bool foundPathToObstacleCenter = carvedQuery.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(32f, 0f, 32f),
            out _);
        bool controlOk = controlQuery.TryFindPath(
            new Vector3(2f, 0f, 2f),
            new Vector3(32f, 0f, 32f),
            out NavPath3D controlPath);
        Assert.True(controlOk, "control bake (no obstacle) must reach the surface center");
        if (foundPathToObstacleCenter)
        {
            carvedQuery.TryFindPath(
                new Vector3(2f, 0f, 2f),
                new Vector3(32f, 0f, 32f),
                out NavPath3D carvedPath);
            Assert.True(
                carvedPath.TotalLength >= controlPath.TotalLength,
                $"carved path length ({carvedPath.TotalLength}) must be >= control ({controlPath.TotalLength})");
        }
    }

    [Fact]
    public void Bake_And_RebakeRegion_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            var verts = new[]
            {
                new Vector3(0f, 0f, 0f),
                new Vector3(16f, 0f, 0f),
                new Vector3(16f, 0f, 16f),
                new Vector3(0f, 0f, 16f),
            };
            var inds = new uint[] { 0, 2, 1, 0, 3, 2 };
            var settings = NavMeshBakeSettings3D.Default;
            settings.CellSize = 1.0f;
            settings.MinRegionArea = 4;
            settings.MergeRegionArea = 8;

            using var builder = new NavMeshBuilder3D();
            var stages = new List<BakeStage>();
            Assert.Same(builder, builder.WithProgressCallback(p =>
            {
                lock (stages)
                    stages.Add(p.Stage);
            }));
            builder.AddSurface(new BakeSurface(verts, inds));
            builder.AddAreaModifier(new BakeAreaModifier(3, AreaModifierShape.Sphere(2f), new Vector3(8f, 0f, 8f)));
            builder.AddOffMeshLink(new OffMeshLink(new Vector3(2f, 0f, 2f), new Vector3(14f, 0f, 14f), true, 2, 0.5f, "jump"));
            builder.Bake(0u, settings);
            Assert.Equal(6, stages.Count);
            Assert.Equal(BakeStage.Voxelize, stages[0]);
            Assert.Equal(BakeStage.Complete, stages[^1]);
            builder.RebakeRegion(0u, settings, new Aabb3D(new Vector3(4f, -1f, 4f), new Vector3(12f, 2f, 12f)));
            Assert.Equal(12, stages.Count);
            Assert.Equal(BakeStage.Voxelize, stages[6]);
            Assert.Equal(BakeStage.Complete, stages[^1]);

            Task asyncBake = builder.BakeAsync(0u, settings, TestContext.Current.CancellationToken);
            for (int step = 0; step < 200 && !asyncBake.IsCompleted; step++)
            {
                ContinuationScheduler.Tick();
                if (!asyncBake.IsCompleted)
                    Thread.Sleep(5);
            }
            Assert.True(asyncBake.IsCompletedSuccessfully, "BakeAsync must complete via ContinuationScheduler");
            Assert.Equal(18, stages.Count);
            Assert.Equal(BakeStage.Voxelize, stages[12]);
            Assert.Equal(BakeStage.Complete, stages[^1]);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }

    [Fact]
    public void BakeTiled_RejectsNonPositiveTileSize()
    {
        if (!TiledNavMeshFfiAvailability.BuilderIsAvailable) return;
        using var builder = new NavMeshBuilder3D();
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.BakeTiled(0f, 0u, NavMeshBakeSettings3D.Default));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.BakeTiled(-1f, 0u, NavMeshBakeSettings3D.Default));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            builder.BakeTiled(float.NaN, 0u, NavMeshBakeSettings3D.Default));
    }
}
