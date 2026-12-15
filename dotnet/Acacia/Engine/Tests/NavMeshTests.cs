using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation2D;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// C# binding-side smoke tests for the navigation API. The behavioural
/// guarantees for the pathfind / sample / area-cost surface live in the
/// Rust crate's ffi tests (`acacia-scripting-ffi::ffi::navigation::tests`);
/// these tests check that the managed wrappers compile, marshal correctly,
/// and respect the empty/zero defaults when the native runtime is not loaded.
/// </summary>
public class NavMeshTests
{
    [Fact]
    public void FfiNavMeshHit3D_Layout_Is_36_Bytes()
    {
        Assert.Equal(36, Marshal.SizeOf<FfiNavMeshHit3D>());
    }

    [Fact]
    public void FfiNavMeshHit3D_Position_Offset_Is_0()
    {
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshHit3D>("Position").ToInt32());
    }

    [Fact]
    public void FfiNavMeshHit3D_Distance_Offset_Is_24()
    {
        Assert.Equal(24, Marshal.OffsetOf<FfiNavMeshHit3D>("Distance").ToInt32());
    }

    [Fact]
    public void FfiNavMeshHit2D_Layout_Matches_The_Native_Struct()
    {
        Assert.Equal(28, Marshal.SizeOf<FfiNavMeshHit2D>());
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshHit2D>("Position").ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiNavMeshHit2D>("Normal").ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiNavMeshHit2D>("Distance").ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiNavMeshHit2D>("PolygonIndex").ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiNavMeshHit2D>("Area").ToInt32());
    }

    [Fact]
    public void NavMeshHit2D_Constructor_Roundtrip()
    {
        var hit = new NavMeshHit2D(new Vector2(1, 2), Vector2.UnitY, 4.5f, 3u, 7);
        Assert.Equal(new Vector2(1, 2), hit.Position);
        Assert.Equal(Vector2.UnitY, hit.Normal);
        Assert.Equal(4.5f, hit.Distance);
        Assert.Equal(3u, hit.PolygonIndex);
        Assert.Equal(7, hit.Area);
    }

    [Fact]
    public void NavPath3D_Empty_Has_No_Waypoints()
    {
        var p = NavPath3D.Empty;
        Assert.True(p.IsEmpty);
        Assert.Empty(p.Waypoints);
        Assert.Equal(0f, p.TotalLength);
        Assert.False(p.IsComplete);
    }

    [Fact]
    public void NavMeshHit3D_Constructor_Roundtrip()
    {
        var hit = new NavMeshHit3D(new Vector3(1, 2, 3), Vector3.UnitY, 4.5f, 12u, 7);
        Assert.Equal(new Vector3(1, 2, 3), hit.Position);
        Assert.Equal(Vector3.UnitY, hit.Normal);
        Assert.Equal(4.5f, hit.Distance);
        Assert.Equal(12u, hit.PolygonIndex);
        Assert.Equal(7, hit.Area);
    }

    [Fact]
    public void OffMeshLink_Constructor_Roundtrip()
    {
        var link = new OffMeshLink(
            new Vector3(1, 2, 3),
            new Vector3(4, 5, 6),
            bidirectional: true,
            area: 3,
            width: 0.75f,
            tag: "Jump");
        Assert.Equal(new Vector3(1, 2, 3), link.Start);
        Assert.Equal(new Vector3(4, 5, 6), link.End);
        Assert.True(link.Bidirectional);
        Assert.Equal((byte)3, link.Area);
        Assert.Equal(0.75f, link.Width);
        Assert.Equal("Jump", link.Tag);
    }

    [Fact]
    public void NavMeshSurface3D_Defaults()
    {
        // We can't instantiate Component subclasses directly (the engine owns the
        // entity-ref), but we can sanity-check the inspector defaults exposed.
        var surface = new NavMeshSurface3D(new EntityRef());
        Assert.Empty(surface.AgentTypeIds);
        Assert.Equal(-1, surface.AreaOverride);
        Assert.True(surface.CollectChildren);
    }

    [Fact]
    public void NavMeshObstacle2D_And_3D_Defaults_And_Shapes()
    {
        var obstacle2D = new NavMeshObstacle2D(new EntityRef());
        Assert.Equal(ObstacleShape2D.Box(new Vector2(0.5f, 0.5f)), obstacle2D.Shape);
        Assert.Equal(ObstacleShape2DKind.Box, obstacle2D.Shape.Kind);
        Assert.Equal(new Vector2(0.5f, 0.5f), obstacle2D.Shape.HalfExtents);
        Assert.Throws<InvalidOperationException>(() => _ = obstacle2D.Shape.Radius);
        var circle2D = ObstacleShape2D.Circle(1.5f);
        obstacle2D.Shape = circle2D;
        Assert.Equal(ObstacleShape2DKind.Circle, obstacle2D.Shape.Kind);
        Assert.Equal(1.5f, obstacle2D.Shape.Radius);
        Assert.Throws<InvalidOperationException>(() => _ = obstacle2D.Shape.HalfExtents);
        Assert.NotEqual(ObstacleShape2D.Default, circle2D);
        Assert.Equal(circle2D.GetHashCode(), ObstacleShape2D.Circle(1.5f).GetHashCode());
        Assert.True(obstacle2D.Carve);
        Assert.Equal(0.1f, obstacle2D.CarveMoveThreshold);
        Assert.Null(typeof(NavMeshObstacle2D).GetProperty("Size"));
        Assert.Null(typeof(NavMeshObstacle2D).GetProperty("Radius"));

        var obstacle3D = new NavMeshObstacle3D(new EntityRef());
        Assert.Equal(ObstacleShape3D.Box(new Vector3(0.5f, 0.5f, 0.5f)), obstacle3D.Shape);
        Assert.Equal(ObstacleShape3DKind.Box, obstacle3D.Shape.Kind);
        Assert.Equal(new Vector3(0.5f, 0.5f, 0.5f), obstacle3D.Shape.HalfExtents);
        Assert.Throws<InvalidOperationException>(() => _ = obstacle3D.Shape.Radius);
        Assert.Throws<InvalidOperationException>(() => _ = obstacle3D.Shape.Height);
        var cylinder3D = ObstacleShape3D.Cylinder(1.25f, 3.0f);
        obstacle3D.Shape = cylinder3D;
        Assert.Equal(ObstacleShape3DKind.Cylinder, obstacle3D.Shape.Kind);
        Assert.Equal(1.25f, obstacle3D.Shape.Radius);
        Assert.Equal(3.0f, obstacle3D.Shape.Height);
        Assert.Throws<InvalidOperationException>(() => _ = obstacle3D.Shape.HalfExtents);
        Assert.NotEqual(ObstacleShape3D.Default, cylinder3D);
        Assert.Equal(cylinder3D.GetHashCode(), ObstacleShape3D.Cylinder(1.25f, 3.0f).GetHashCode());
        Assert.True(obstacle3D.Carve);
        Assert.Equal(0.1f, obstacle3D.CarveMoveThreshold);
        Assert.Null(typeof(NavMeshObstacle3D).GetProperty("Size"));
        Assert.Null(typeof(NavMeshObstacle3D).GetProperty("Radius"));
        Assert.Null(typeof(NavMeshObstacle3D).GetProperty("Height"));
    }

    [Fact]
    public void NavMeshAgent3D_Config_Defaults()
    {
        var agent = new NavMeshAgent3D(new EntityRef());
        Assert.Equal(0u, agent.AgentTypeId);
        Assert.Equal(3.5f, agent.Speed);
        Assert.Equal(120.0f, agent.AngularSpeed);
        Assert.Equal(8.0f, agent.Acceleration);
        Assert.Equal(0.1f, agent.StoppingDistance);
        Assert.True(agent.AvoidanceEnabled);
        Assert.Equal(50, agent.AvoidancePriority);
        Assert.True(agent.AutoBraking);
    }

    [Fact]
    public void NavAreaCosts_Get_OutOfRange_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Get(0u, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Get(0u, 64));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Get(0u, 256));
    }

    [Fact]
    public void NavAreaCosts_Set_InvalidInput_ThrowsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(0u, 64, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(0u, 256, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(0u, -1, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(0u, 0, -1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(0u, 0, float.NaN));
    }

    [Fact]
    public void Navigation_Surface_Exposes_Public_API()
    {
        // Reflect over the API surface to lock the public shape without invoking
        // any native calls.
        var costs = typeof(NavAreaCosts);
        Assert.NotNull(costs.GetMethod("Set", new[] { typeof(uint), typeof(int), typeof(float) }));
        Assert.NotNull(costs.GetMethod("Get", new[] { typeof(uint), typeof(int) }));
        Assert.Null(costs.GetMethod("Set", new[] { typeof(int), typeof(float) }));
        Assert.Null(costs.GetMethod("Get", new[] { typeof(int) }));
        Assert.Null(costs.GetMethod("BakeTiled"));
        Assert.Null(costs.GetProperty("DefaultBakeSettings"));
        Assert.Null(costs.GetMethod("FindPath"));
        Assert.Null(costs.GetMethod("FindPathAsync"));
        Assert.Null(costs.GetMethod("SamplePosition"));
        Assert.Null(costs.GetMethod("IsReachable"));
        Assert.Null(costs.GetMethod("Raycast"));

        var three = typeof(NavigationWorld3D);
        Assert.NotNull(three.GetMethod("FindPath", new[] { typeof(Vector3), typeof(Vector3), typeof(uint) }));
        Assert.NotNull(three.GetMethod("FindPathAsync"));
        Assert.NotNull(three.GetMethod("SamplePosition"));
        Assert.NotNull(three.GetMethod("IsReachable"));
        Assert.NotNull(three.GetMethod("Raycast"));
        Assert.Equal(typeof(uint[]), three.GetProperty("LoadedAgentTypes")!.PropertyType);
        Assert.NotNull(three.GetMethod("NavMeshStats", new[] { typeof(uint) }));
        Assert.NotNull(three.GetMethod("RegisterTiledNavMesh", new[] { typeof(uint), typeof(TiledNavMesh) }));
        Assert.NotNull(three.GetMethod("UnregisterTiledNavMesh", new[] { typeof(uint) }));
        Assert.Null(three.GetMethod("BakeTiled"));
        Assert.Null(three.GetMethod("Set", new[] { typeof(int), typeof(float) }));
        Assert.Null(three.GetMethod("Get", new[] { typeof(int) }));

        var two = typeof(NavigationWorld2D);
        Assert.NotNull(two.GetMethod("FindPath", new[] { typeof(Vector2), typeof(Vector2), typeof(uint) }));
        Assert.NotNull(two.GetMethod("FindPathAsync"));
        Assert.NotNull(two.GetMethod("SamplePosition"));
        Assert.NotNull(two.GetMethod("IsReachable"));
        Assert.NotNull(two.GetMethod("Raycast"));
        Assert.Equal(typeof(uint[]), two.GetProperty("LoadedAgentTypes")!.PropertyType);
        Assert.NotNull(two.GetMethod("NavMeshStats", new[] { typeof(uint) }));
        Assert.Null(two.GetMethod("Set", new[] { typeof(int), typeof(float) }));
        Assert.Null(two.GetMethod("Get", new[] { typeof(int) }));

        var settings = typeof(NavMeshBakeSettings3D);
        Assert.NotNull(settings.GetProperty("Default"));
        Assert.False(typeof(FfiNavMeshBakeSettings3D).IsPublic);

        (Type Type, string Namespace)[] movedTypes =
        {
            (typeof(NavAreaCosts), "Acacia.Engine.Navigation"),
            (typeof(NavDebugFlags), "Acacia.Engine.Navigation"),
            (typeof(NavDebugConfig), "Acacia.Engine.Navigation"),
            (typeof(NavigationWorld2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshAgent2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshBuilder2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshBakeSettings2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshHit2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshStats2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavPath2D), "Acacia.Engine.Navigation2D"),
            (typeof(ObstacleShape2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshObstacle2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshSurface2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavigationWorld3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshAgent3D), "Acacia.Engine.Navigation3D"),
            (typeof(BakeSurface), "Acacia.Engine.Navigation3D"),
            (typeof(BakeObstacle), "Acacia.Engine.Navigation3D"),
            (typeof(BakeProgress), "Acacia.Engine.Navigation3D"),
            (typeof(BakeStage), "Acacia.Engine.Navigation3D"),
            (typeof(BakeAreaModifier), "Acacia.Engine.Navigation3D"),
            (typeof(AreaModifierShape), "Acacia.Engine.Navigation3D"),
            (typeof(AreaModifierShapeKind), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshBuilder3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshBakeSettings3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshStats3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshHit3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavPath3D), "Acacia.Engine.Navigation3D"),
            (typeof(TiledNavMesh), "Acacia.Engine.Navigation3D"),
            (typeof(TiledNavMeshQuery), "Acacia.Engine.Navigation3D"),
            (typeof(TiledPoly), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshTile), "Acacia.Engine.Navigation3D"),
            (typeof(TileCoord), "Acacia.Engine.Navigation3D"),
            (typeof(TileSource), "Acacia.Engine.Navigation3D"),
            (typeof(FilesystemTileSource), "Acacia.Engine.Navigation3D"),
            (typeof(StreamingTickResult), "Acacia.Engine.Navigation3D"),
            (typeof(TileRetryPolicy), "Acacia.Engine.Navigation3D"),
            (typeof(ObstacleShape3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshObstacle3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshSurface3D), "Acacia.Engine.Navigation3D"),
            (typeof(OffMeshLink), "Acacia.Engine.Navigation3D"),
        };
        var engineAssembly = typeof(NavAreaCosts).Assembly;

        foreach ((Type type, string expectedNamespace) in movedTypes)
        {
            Assert.Equal(expectedNamespace, type.Namespace);
            Assert.Null(engineAssembly.GetType($"Acacia.Engine.{type.Name}", throwOnError: false));
        }

        Assert.Null(engineAssembly.GetType("Acacia.Engine.OffMeshLinkData", throwOnError: false));

        Assert.Null(engineAssembly.GetType("Acacia.Engine.Navigation.NavMesh", throwOnError: false));
        Assert.Null(engineAssembly.GetType("Acacia.Engine.Navigation.NavMeshDebug3D", throwOnError: false));
        Assert.Null(engineAssembly.GetType("Acacia.Engine.Navigation.TiledNavMesh3D", throwOnError: false));
        Assert.Null(engineAssembly.GetType("Acacia.Engine.Navigation2D.NavMesh2D", throwOnError: false));
        Assert.Null(engineAssembly.GetType("Acacia.Engine.Navigation3D.NavMesh3D", throwOnError: false));

        Assert.NotNull(engineAssembly.GetType(
            "Acacia.Engine.Navigation.NavigationGuards",
            throwOnError: false));
        Assert.Null(engineAssembly.GetType("Acacia.Engine.NavigationGuards", throwOnError: false));
        Assert.NotNull(engineAssembly.GetType(
            "Acacia.Engine.Navigation.NavigationErrorCodes",
            throwOnError: false));
        Assert.Null(engineAssembly.GetType("Acacia.Engine.NavigationErrorCodes", throwOnError: false));
    }

    [Fact]
    public void NavMeshAgent3D_Exposes_Public_API()
    {
        var t = typeof(NavMeshAgent3D);
        Assert.NotNull(t.GetMethod("SetDestination"));
        Assert.NotNull(t.GetMethod("ResetPath"));
        Assert.NotNull(t.GetMethod("Warp"));
        Assert.NotNull(t.GetMethod("CompleteOffMeshLink"));
        Assert.NotNull(t.GetMethod("MoveBy"));
        Assert.NotNull(t.GetProperty("Velocity"));
        Assert.NotNull(t.GetProperty("DesiredVelocity"));
        Assert.NotNull(t.GetProperty("Radius"));
        Assert.NotNull(t.GetProperty("HasPath"));
        Assert.NotNull(t.GetProperty("PathPending"));
        Assert.NotNull(t.GetProperty("IsOnOffMeshLink"));
        Assert.Equal(typeof(OffMeshLink?), t.GetProperty("CurrentOffMeshLink")?.PropertyType);
        Assert.NotNull(t.GetProperty("HasReachedDestination"));
        Assert.NotNull(t.GetProperty("Destination"));
        Assert.NotNull(t.GetProperty("PathGeneration"));
        Assert.NotNull(t.GetProperty("LastTiledGeneration"));
        Assert.NotNull(t.GetProperty("RemainingDistance"));
        Assert.NotNull(t.GetProperty("Path"));

        var twoAgent = typeof(NavMeshAgent2D);
        Assert.Equal(typeof(uint), twoAgent.GetProperty("PathGeneration")?.PropertyType);
        Assert.Equal(typeof(uint), t.GetProperty("PathGeneration")?.PropertyType);
        Assert.Equal(typeof(ulong), t.GetProperty("LastTiledGeneration")?.PropertyType);
    }

    [Fact]
    public void NavMeshAgent3D_Radius_Default_Is_HalfMeter()
    {
        var agent = new NavMeshAgent3D(new EntityRef());
        Assert.Equal(0.5f, agent.Radius);
    }

    [Fact]
    public void NavMeshAgent3D_Radius_Setter_Round_Trips()
    {
        var agent = new NavMeshAgent3D(new EntityRef())
        {
            Radius = 1.25f,
        };
        Assert.Equal(1.25f, agent.Radius);
    }

    [Fact]
    public void NavigationWorld_StaticQueries_RejectInvalidInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld3D.FindPath(new Vector3(float.NaN, 0f, 0f), Vector3.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
        {
            _ = NavigationWorld3D.FindPathAsync(Vector3.Zero, new Vector3(float.PositiveInfinity, 0f, 0f), cancellationToken: TestContext.Current.CancellationToken);
        });
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld3D.SamplePosition(Vector3.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld3D.Raycast(Vector3.Zero, new Vector3(0f, float.NaN, 0f), out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld2D.FindPath(new Vector2(float.NaN, 0f), Vector2.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld2D.SamplePosition(Vector2.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld2D.Raycast(Vector2.Zero, new Vector2(float.NaN, 0f), out _));
    }

    [Fact]
    public void NavigationComponents_RejectInvalidAuthoringValues()
    {
        var agent = new NavMeshAgent3D(new EntityRef());
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Speed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AngularSpeed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Acceleration = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.StoppingDistance = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Radius = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = 100);

        var surface = new NavMeshSurface3D(new EntityRef());
        Assert.Throws<ArgumentNullException>(() => surface.AgentTypeIds = null!);
        surface.AgentTypeIds = new[] { 1u };
        var ids = surface.AgentTypeIds;
        ids[0] = 99u;
        Assert.Equal(1u, surface.AgentTypeIds[0]);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.AreaOverride = -2);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.AreaOverride = 256);

        var obstacle2D = new NavMeshObstacle2D(new EntityRef());
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle2D.Shape = default);
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Box(new Vector2(1f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Box(new Vector2(float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Circle(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle2D.CarveMoveThreshold = -0.1f);

        var obstacle = new NavMeshObstacle3D(new EntityRef());
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.Shape = default);
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Box(new Vector3(1f, 0f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Box(new Vector3(1f, float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Cylinder(0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Cylinder(1f, -1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.CarveMoveThreshold = -0.1f);
    }

    [Fact]
    public void FfiOffMeshLinkData_Layout_Is_36_Bytes()
    {
        // 2*Vec3 (12 each) + 4 padding bytes + f32 + u32 = 36, align 4.
        Assert.Equal(36, Marshal.SizeOf<FfiOffMeshLinkData>());
    }

    [Fact]
    public void NavMeshAgent3D_MoveBy_Method_Is_Distinct_From_Warp()
    {
        // Reflect that MoveBy and Warp remain independent behaviours.
        var t = typeof(NavMeshAgent3D);
        var moveBy = t.GetMethod("MoveBy");
        var warp = t.GetMethod("Warp");
        Assert.NotNull(moveBy);
        Assert.NotNull(warp);
        Assert.NotEqual(moveBy!.MetadataToken, warp!.MetadataToken);
        Assert.NotNull(typeof(NavMeshAgent2D).GetMethod("MoveBy"));
    }

    [Fact]
    public void OffMeshLink_Tag_Roundtrip_For_Jump()
    {
        var link = new OffMeshLink(
            new Vector3(0, 0, 0),
            new Vector3(5, 0, 0),
            bidirectional: false,
            tag: "jump");
        Assert.Equal("jump", link.Tag);
    }
}
