using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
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
        var hit = new NavMeshHit2D(new Vector2(1, 2), Vector2.UnitY, 4.5f, 3u, new NavAreaId(7));
        Assert.Equal(new Vector2(1, 2), hit.Position);
        Assert.Equal(Vector2.UnitY, hit.Normal);
        Assert.Equal(4.5f, hit.Distance);
        Assert.Equal(3u, hit.PolygonIndex);
        Assert.Equal(new NavAreaId(7), hit.Area);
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
        var hit = new NavMeshHit3D(new Vector3(1, 2, 3), Vector3.UnitY, 4.5f, 12u, new NavAreaId(7));
        Assert.Equal(new Vector3(1, 2, 3), hit.Position);
        Assert.Equal(Vector3.UnitY, hit.Normal);
        Assert.Equal(4.5f, hit.Distance);
        Assert.Equal(12u, hit.PolygonIndex);
        Assert.Equal(new NavAreaId(7), hit.Area);
    }

    [Fact]
    public void OffMeshLink_Constructor_Roundtrip()
    {
        var link = new OffMeshLink(
            new Vector3(1, 2, 3),
            new Vector3(4, 5, 6),
            bidirectional: true,
            area: new NavAreaId(3),
            width: 0.75f,
            tag: "Jump"
        );
        Assert.Equal(new Vector3(1, 2, 3), link.Start);
        Assert.Equal(new Vector3(4, 5, 6), link.End);
        Assert.True(link.Bidirectional);
        Assert.Equal(new NavAreaId(3), link.Area);
        Assert.Equal(0.75f, link.Width);
        Assert.Equal("Jump", link.Tag);
    }

    [Fact]
    public void NavMeshSurface3D_Defaults()
    {
        // We can't instantiate Component subclasses directly (the engine owns the
        // entity-ref), but we can sanity-check the inspector defaults exposed.
        var surface = new NavMeshSurface3D(new Entity());
        Assert.Empty(surface.AgentTypeIds);
        Assert.Null(surface.AreaOverride);
        Assert.True(surface.CollectChildren);
    }

    [Fact]
    public void NavMeshObstacle2D_And_3D_Defaults_And_Shapes()
    {
        var obstacle2D = new NavMeshObstacle2D(new Entity());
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

        var obstacle3D = new NavMeshObstacle3D(new Entity());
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
    }

    [Fact]
    public void NavMeshAgent3D_Config_Defaults()
    {
        var agent = new NavMeshAgent3D(new Entity());
        Assert.Equal(default(NavAgentTypeId), agent.AgentTypeId);
        Assert.Equal(3.5f, agent.Speed);
        Assert.Equal(120f * AcaciaMath.Deg2Rad, agent.AngularSpeed);
        Assert.Equal(8.0f, agent.Acceleration);
        Assert.Equal(0.1f, agent.StoppingDistance);
        Assert.True(agent.AvoidanceEnabled);
        Assert.Equal(50, agent.AvoidancePriority);
        Assert.True(agent.AutoBraking);
    }

    [Fact]
    public void NavMeshAgent2D_AngularSpeed_Defaults_To_120_Degrees_Per_Second()
    {
        var agent = new NavMeshAgent2D(new Entity());
        Assert.Equal(120f * AcaciaMath.Deg2Rad, agent.AngularSpeed);
    }

    [Fact]
    public void NavAreaCosts_Get_OutOfRange_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Get(default, new NavAreaId(64)));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Get(default, new NavAreaId(255)));
    }

    [Fact]
    public void NavAreaCosts_Set_InvalidInput_ThrowsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(default, new NavAreaId(64), 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(default, new NavAreaId(255), 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(default, default, -1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(default, default, float.NaN));
    }

    [Fact]
    public void Navigation_Surface_Exposes_Public_API()
    {
        Assert.False(typeof(FfiNavMeshBakeSettings3D).IsPublic);
    }

    [Fact]
    public void NavMeshAgent3D_Radius_Default_Is_HalfMeter()
    {
        var agent = new NavMeshAgent3D(new Entity());
        Assert.Equal(0.5f, agent.Radius);
    }

    [Fact]
    public void NavMeshAgent3D_Radius_Setter_Round_Trips()
    {
        var agent = new NavMeshAgent3D(new Entity()) { Radius = 1.25f };
        Assert.Equal(1.25f, agent.Radius);
    }

    [Fact]
    public void NavigationWorld_StaticQueries_RejectInvalidInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld3D.FindPath(new Vector3(float.NaN, 0f, 0f), Vector3.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
        {
            _ = NavigationWorld3D.FindPathAsync(
                Vector3.Zero,
                new Vector3(float.PositiveInfinity, 0f, 0f),
                cancellationToken: TestContext.Current.CancellationToken
            );
        });
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld3D.SamplePosition(Vector3.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld3D.Raycast(Vector3.Zero, new Vector3(0f, float.NaN, 0f), out _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld2D.FindPath(new Vector2(float.NaN, 0f), Vector2.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld2D.SamplePosition(Vector2.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld2D.Raycast(Vector2.Zero, new Vector2(float.NaN, 0f), out _)
        );
    }

    [Fact]
    public void NavigationComponents_RejectInvalidAuthoringValues()
    {
        var agent = new NavMeshAgent3D(new Entity());
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Speed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AngularSpeed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Acceleration = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.StoppingDistance = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Radius = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = 100);

        var surface = new NavMeshSurface3D(new Entity());
        Assert.Throws<ArgumentNullException>(() => surface.AgentTypeIds = null!);
        surface.AgentTypeIds = new[] { new NavAgentTypeId(1) };
        var ids = surface.AgentTypeIds;
        ids[0] = new NavAgentTypeId(99);
        Assert.Equal(new NavAgentTypeId(1), surface.AgentTypeIds[0]);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.AreaOverride = new NavAreaId(64));
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.AreaOverride = new NavAreaId(255));

        var obstacle2D = new NavMeshObstacle2D(new Entity());
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle2D.Shape = default);
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Box(new Vector2(1f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Box(new Vector2(float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Circle(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle2D.CarveMoveThreshold = -0.1f);

        var obstacle = new NavMeshObstacle3D(new Entity());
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
    public void OffMeshLink_Tag_Roundtrip_For_Jump()
    {
        var link = new OffMeshLink(new Vector3(0, 0, 0), new Vector3(5, 0, 0), bidirectional: false, tag: "jump");
        Assert.Equal("jump", link.Tag);
    }
}
