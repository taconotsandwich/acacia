using System.Numerics;
using System.Runtime.InteropServices;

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
    public void FfiNavMeshHit_Layout_Is_36_Bytes()
    {
        Assert.Equal(36, Marshal.SizeOf<FfiNavMeshHit>());
    }

    [Fact]
    public void FfiNavMeshHit_Position_Offset_Is_0()
    {
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshHit>("Position").ToInt32());
    }

    [Fact]
    public void FfiNavMeshHit_Distance_Offset_Is_24()
    {
        Assert.Equal(24, Marshal.OffsetOf<FfiNavMeshHit>("Distance").ToInt32());
    }

    [Fact]
    public void NavPath_Empty_Has_No_Waypoints()
    {
        var p = NavPath.Empty;
        Assert.True(p.IsEmpty);
        Assert.Empty(p.Waypoints);
        Assert.Equal(0f, p.TotalLength);
        Assert.False(p.IsComplete);
    }

    [Fact]
    public void NavMeshHit_Constructor_Roundtrip()
    {
        var hit = new NavMeshHit(new Vector3(1, 2, 3), Vector3.UnitY, 4.5f, 7);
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
    public void NavMeshSurface_Defaults()
    {
        // We can't instantiate Component subclasses directly (the engine owns the
        // entity-ref), but we can sanity-check the inspector defaults exposed.
        var surface = new NavMeshSurface3D(new EntityRef());
        Assert.Empty(surface.AgentTypeIds);
        Assert.Equal(-1, surface.AreaOverride);
        Assert.True(surface.CollectChildren);
    }

    [Fact]
    public void NavMeshObstacle_Defaults()
    {
        var obstacle = new NavMeshObstacle3D(new EntityRef());
        Assert.Equal(ObstacleShape.Box, obstacle.Shape);
        Assert.Equal(Vector3.One, obstacle.Size);
        Assert.True(obstacle.Carve);
        Assert.Equal(0.1f, obstacle.CarveMoveThreshold);
    }

    [Fact]
    public void NavMeshAgent_Config_Defaults()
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
    public void NavMesh_GetAreaCost_OutOfRange_Returns_Zero()
    {
        // Negative area index short-circuits before reaching the native layer.
        Assert.Equal(0f, NavMesh.GetAreaCost(-1));
    }

    [Fact]
    public void NavMesh_SetAreaCost_OutOfRange_Is_NoOp()
    {
        // Negative area index short-circuits; this must not throw.
        var ex = Record.Exception(() => NavMesh.SetAreaCost(-1, 1.0f));
        Assert.Null(ex);
    }

    [Fact]
    public void NavMesh_Surface_Exposes_Public_API()
    {
        // Reflect over the API surface to lock the public shape without invoking
        // any native calls.
        var t = typeof(NavMesh);
        Assert.NotNull(t.GetMethod("FindPath", new[] { typeof(Vector3), typeof(Vector3), typeof(int) }));
        Assert.NotNull(t.GetMethod("FindPathAsync"));
        Assert.NotNull(t.GetMethod("SamplePosition"));
        Assert.NotNull(t.GetMethod("IsReachable"));
        Assert.NotNull(t.GetMethod("Raycast"));
        Assert.NotNull(t.GetMethod("SetAreaCost", new[] { typeof(int), typeof(float) }));
        Assert.NotNull(t.GetMethod("GetAreaCost", new[] { typeof(int) }));
    }

    [Fact]
    public void NavMeshAgent_Exposes_Public_API()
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
    public void NavMeshAgent_Radius_Default_Is_HalfMeter()
    {
        var agent = new NavMeshAgent3D(new EntityRef());
        Assert.Equal(0.5f, agent.Radius);
    }

    [Fact]
    public void NavMeshAgent_Radius_Setter_Round_Trips()
    {
        var agent = new NavMeshAgent3D(new EntityRef())
        {
            Radius = 1.25f,
        };
        Assert.Equal(1.25f, agent.Radius);
    }

    [Fact]
    public void FfiOffMeshLinkData_Layout_Is_36_Bytes()
    {
        // 2*Vec3 (12 each) + 4 padding bytes + f32 + u32 = 36, align 4.
        Assert.Equal(36, Marshal.SizeOf<FfiOffMeshLinkData>());
    }

    [Fact]
    public void NavMeshAgent_Move_Method_Is_Distinct_From_Warp()
    {
        // Reflect that Move and Warp are independent methods so a behavioural
        // refactor cannot silently re-alias them.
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
