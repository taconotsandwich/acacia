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
        var hit = new NavMeshHit3D(new Vector3(1, 2, 3), Vector3.UnitY, 4.5f, 7);
        Assert.Equal(new Vector3(1, 2, 3), hit.Position);
        Assert.Equal(Vector3.UnitY, hit.Normal);
        Assert.Equal(4.5f, hit.Distance);
        Assert.Equal(7, hit.Area);
    }

    [Fact]
    public void OffMeshLinkData_Constructor_Roundtrip()
    {
        var link = new OffMeshLinkData(
            new Vector3(1, 2, 3),
            new Vector3(4, 5, 6),
            "Jump",
            bidirectional: true);
        Assert.Equal(new Vector3(1, 2, 3), link.StartPosition);
        Assert.Equal(new Vector3(4, 5, 6), link.EndPosition);
        Assert.Equal("Jump", link.Tag);
        Assert.True(link.IsBidirectional);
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
    public void NavMeshObstacle3D_Defaults()
    {
        var obstacle = new NavMeshObstacle3D(new EntityRef());
        Assert.Equal(ObstacleShape3D.Box, obstacle.Shape);
        Assert.Equal(Vector3.One, obstacle.Size);
        Assert.True(obstacle.Carve);
        Assert.Equal(0.1f, obstacle.CarveMoveThreshold);
    }

    [Fact]
    public void NavMeshAgent3D_Config_Defaults()
    {
        var agent = new NavMeshAgent3D(new EntityRef());
        Assert.Equal(0, agent.AgentTypeId);
        Assert.Equal(3.5f, agent.Speed);
        Assert.Equal(120.0f, agent.AngularSpeed);
        Assert.Equal(8.0f, agent.Acceleration);
        Assert.Equal(0.1f, agent.StoppingDistance);
        Assert.True(agent.AvoidanceEnabled);
        Assert.Equal(50, agent.AvoidancePriority);
        Assert.True(agent.AutoBraking);
    }

    [Fact]
    public void NavMesh_GetAreaCost_OutOfRange_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.GetAreaCost(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.GetAreaCost(64));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.GetAreaCost(256));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.GetAreaCost(-1, 0));
    }

    [Fact]
    public void NavMesh_SetAreaCost_InvalidInput_ThrowsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.SetAreaCost(-1, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.SetAreaCost(64, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.SetAreaCost(256, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.SetAreaCost(0, -1, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.SetAreaCost(0, 0, -1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh.SetAreaCost(0, 0, float.NaN));
    }

    [Fact]
    public void NavMesh_Surface_Exposes_Public_API()
    {
        // Reflect over the API surface to lock the public shape without invoking
        // any native calls.
        var neutral = typeof(NavMesh);
        Assert.NotNull(neutral.GetMethod("SetAreaCost", new[] { typeof(int), typeof(float) }));
        Assert.NotNull(neutral.GetMethod("SetAreaCost", new[] { typeof(int), typeof(int), typeof(float) }));
        Assert.NotNull(neutral.GetMethod("GetAreaCost", new[] { typeof(int) }));
        Assert.NotNull(neutral.GetMethod("GetAreaCost", new[] { typeof(int), typeof(int) }));
        Assert.Null(neutral.GetMethod("BakeTiled"));
        Assert.NotNull(neutral.GetProperty("DefaultBakeSettings"));
        Assert.Null(neutral.GetMethod("FindPath"));
        Assert.Null(neutral.GetMethod("FindPathAsync"));
        Assert.Null(neutral.GetMethod("SamplePosition"));
        Assert.Null(neutral.GetMethod("IsReachable"));
        Assert.Null(neutral.GetMethod("Raycast"));

        var three = typeof(NavMesh3D);
        Assert.NotNull(three.GetMethod("FindPath", new[] { typeof(Vector3), typeof(Vector3), typeof(int) }));
        Assert.NotNull(three.GetMethod("FindPathAsync"));
        Assert.NotNull(three.GetMethod("SamplePosition"));
        Assert.NotNull(three.GetMethod("IsReachable"));
        Assert.NotNull(three.GetMethod("Raycast"));
        Assert.NotNull(three.GetMethod("BakeTiled"));
        Assert.Null(three.GetMethod("SetAreaCost", new[] { typeof(int), typeof(float) }));
        Assert.Null(three.GetMethod("GetAreaCost", new[] { typeof(int) }));

        var two = typeof(NavMesh2D);
        Assert.NotNull(two.GetMethod("FindPath", new[] { typeof(Vector2), typeof(Vector2), typeof(int) }));
        Assert.NotNull(two.GetMethod("FindPathAsync"));
        Assert.NotNull(two.GetMethod("SamplePosition"));
        Assert.NotNull(two.GetMethod("IsReachable"));
        Assert.NotNull(two.GetMethod("Raycast"));
        Assert.Null(two.GetMethod("SetAreaCost", new[] { typeof(int), typeof(float) }));
        Assert.Null(two.GetMethod("GetAreaCost", new[] { typeof(int) }));

        (Type Type, string Namespace)[] movedTypes =
        {
            (typeof(NavMesh), "Acacia.Engine.Navigation"),
            (typeof(NavMeshBuilder3D), "Acacia.Engine.Navigation"),
            (typeof(NavDebugFlags), "Acacia.Engine.Navigation"),
            (typeof(NavDebugConfig), "Acacia.Engine.Navigation"),
            (typeof(NavMeshStats3D), "Acacia.Engine.Navigation"),
            (typeof(NavMeshDebug3D), "Acacia.Engine.Navigation"),
            (typeof(NavMeshHit3D), "Acacia.Engine.Navigation"),
            (typeof(NavMeshHit2D), "Acacia.Engine.Navigation"),
            (typeof(NavPath3D), "Acacia.Engine.Navigation"),
            (typeof(NavPath2D), "Acacia.Engine.Navigation"),
            (typeof(TiledNavMesh3D), "Acacia.Engine.Navigation"),
            (typeof(StreamingTickResult), "Acacia.Engine.Navigation"),
            (typeof(TileRetryPolicy), "Acacia.Engine.Navigation"),
            (typeof(NavMesh2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshAgent2D), "Acacia.Engine.Navigation2D"),
            (typeof(ObstacleShape2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshObstacle2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMeshSurface2D), "Acacia.Engine.Navigation2D"),
            (typeof(NavMesh3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshAgent3D), "Acacia.Engine.Navigation3D"),
            (typeof(ObstacleShape3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshObstacle3D), "Acacia.Engine.Navigation3D"),
            (typeof(NavMeshSurface3D), "Acacia.Engine.Navigation3D"),
        };
        var engineAssembly = typeof(NavMesh).Assembly;

        foreach ((Type type, string expectedNamespace) in movedTypes)
        {
            Assert.Equal(expectedNamespace, type.Namespace);
            Assert.Null(engineAssembly.GetType($"Acacia.Engine.{type.Name}", throwOnError: false));
        }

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
        Assert.NotNull(t.GetMethod("Move"));
        Assert.NotNull(t.GetProperty("Velocity"));
        Assert.NotNull(t.GetProperty("DesiredVelocity"));
        Assert.NotNull(t.GetProperty("Radius"));
        Assert.NotNull(t.GetProperty("HasPath"));
        Assert.NotNull(t.GetProperty("PathPending"));
        Assert.NotNull(t.GetProperty("IsOnOffMeshLink"));
        Assert.NotNull(t.GetProperty("CurrentOffMeshLink"));
        Assert.NotNull(t.GetProperty("HasReachedDestination"));
        Assert.NotNull(t.GetProperty("Destination"));
        Assert.NotNull(t.GetProperty("RemainingDistance"));
        Assert.NotNull(t.GetProperty("Path"));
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
    public void NavMesh_StaticQueries_RejectInvalidInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh3D.FindPath(new Vector3(float.NaN, 0f, 0f), Vector3.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh3D.FindPath(Vector3.Zero, Vector3.One, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
        {
            _ = NavMesh3D.FindPathAsync(Vector3.Zero, new Vector3(float.PositiveInfinity, 0f, 0f), cancellationToken: TestContext.Current.CancellationToken);
        });
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh3D.SamplePosition(Vector3.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh3D.IsReachable(Vector3.Zero, Vector3.One, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh3D.Raycast(Vector3.Zero, new Vector3(0f, float.NaN, 0f), out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh2D.FindPath(new Vector2(float.NaN, 0f), Vector2.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh2D.SamplePosition(Vector2.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh2D.IsReachable(Vector2.Zero, Vector2.One, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavMesh2D.Raycast(Vector2.Zero, new Vector2(float.NaN, 0f), out _));
    }

    [Fact]
    public void NavigationComponents_RejectInvalidAuthoringValues()
    {
        var agent = new NavMeshAgent3D(new EntityRef());
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AgentTypeId = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Speed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AngularSpeed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Acceleration = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.StoppingDistance = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Radius = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = 100);

        var surface = new NavMeshSurface3D(new EntityRef());
        Assert.Throws<ArgumentNullException>(() => surface.AgentTypeIds = null!);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.AgentTypeIds = new[] { 0, -1 });
        surface.AgentTypeIds = new[] { 1 };
        var ids = surface.AgentTypeIds;
        ids[0] = -1;
        Assert.Equal(1, surface.AgentTypeIds[0]);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.AreaOverride = -2);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.AreaOverride = 256);

        var obstacle = new NavMeshObstacle3D(new EntityRef());
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.Shape = (ObstacleShape3D)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.Size = new Vector3(1f, 0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.Size = new Vector3(1f, float.NaN, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.CarveMoveThreshold = -0.1f);
    }

    [Fact]
    public void FfiOffMeshLinkData_Layout_Is_36_Bytes()
    {
        // 2*Vec3 (12 each) + 4 padding bytes + f32 + u32 = 36, align 4.
        Assert.Equal(36, Marshal.SizeOf<FfiOffMeshLinkData>());
    }

    [Fact]
    public void NavMeshAgent3D_Move_Method_Is_Distinct_From_Warp()
    {
        // Reflect that Move and Warp remain independent behaviours.
        var t = typeof(NavMeshAgent3D);
        var move = t.GetMethod("Move");
        var warp = t.GetMethod("Warp");
        Assert.NotNull(move);
        Assert.NotNull(warp);
        Assert.NotEqual(move!.MetadataToken, warp!.MetadataToken);
    }

    [Fact]
    public void OffMeshLinkData_Tag_Roundtrip_For_Jump()
    {
        // Spec §8 EnemyAI example pattern: agents check the tag string to
        // dispatch to a specific traversal animation.
        var link = new OffMeshLinkData(
            new Vector3(0, 0, 0),
            new Vector3(5, 0, 0),
            "jump",
            bidirectional: false);
        Assert.Equal("jump", link.Tag);
    }
}
