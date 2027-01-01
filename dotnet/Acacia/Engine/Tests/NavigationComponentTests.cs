using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation2D;
using Acacia.Engine.Navigation3D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

// The script harness runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class NavigationComponentTests
{
    [Fact]
    public void Agent2D_SettingsAndDestinationAreThoseOfTheEngine()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "navmesh agent 2D",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        NavMeshAgent2D agent = harness.AddComponent<NavMeshAgent2D>(node);

        Assert.Equal(default, agent.AgentTypeId);
        Assert.Equal((3.5f, 8f), (agent.Speed, agent.Acceleration));
        Assert.Equal(120f * AcaciaMath.Deg2Rad, agent.AngularSpeed);
        Assert.Equal((0.1f, 0.5f), (agent.StoppingDistance, agent.Radius));
        Assert.Equal(50, agent.AvoidancePriority);
        Assert.True(agent.AvoidanceEnabled);
        Assert.True(agent.AutoBraking);
        Assert.Null(agent.Destination);

        agent.AgentTypeId = new NavAgentTypeId(4);
        agent.Speed = 7.25f;
        agent.AngularSpeed = 1f;
        agent.Acceleration = 2f;
        agent.StoppingDistance = 0.25f;
        agent.Radius = 1.25f;
        agent.AvoidancePriority = 99;
        agent.AvoidanceEnabled = false;
        agent.AutoBraking = false;

        // A second wrapper holds nothing of its own, so it can only show the component's values.
        var read = new NavMeshAgent2D(node.Entity);
        Assert.Equal(new NavAgentTypeId(4), read.AgentTypeId);
        Assert.Equal((7.25f, 1f, 2f), (read.Speed, read.AngularSpeed, read.Acceleration));
        Assert.Equal((0.25f, 1.25f, 99), (read.StoppingDistance, read.Radius, read.AvoidancePriority));
        Assert.False(read.AvoidanceEnabled);
        Assert.False(read.AutoBraking);

        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Speed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AngularSpeed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Acceleration = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.StoppingDistance = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Radius = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = 100);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = -1);
        Assert.Equal((7.25f, 99), (agent.Speed, agent.AvoidancePriority));

        Assert.True(agent.SetDestination(new Vector2(3f, 4f)));
        Assert.Equal(new Vector2(3f, 4f), agent.Destination);
        Assert.False(agent.Warp(new(500f, 0f)));
        Assert.Equal(new Vector2(3f, 4f), agent.Destination);

        var bare = new NavMeshAgent2D(World.CreateNode(NodeDimension.D2).Entity);
        foreach (
            Action call in new Action[]
            {
                () => _ = bare.Speed,
                () => bare.Speed = 1f,
                () => _ = bare.Destination,
                () => _ = bare.HasPath,
                () => _ = bare.Velocity,
                () => _ = bare.RemainingDistance,
                () => _ = bare.Path,
                () => bare.SetDestination(new Vector2(3f, 4f)),
                () => bare.Warp(new Vector2(3f, 4f)),
                () => bare.ResetPath(),
            }
        )
            Assert.Equal(NavAgentError.MissingAgent, Assert.Throws<NavAgentException>(call).Error);
    }

    [Fact]
    public void Agent3D_SettingsAndDestinationAreThoseOfTheEngine()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "navmesh agent 3D",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D3);
        NavMeshAgent3D agent = harness.AddComponent<NavMeshAgent3D>(node);

        Assert.Equal(default, agent.AgentTypeId);
        Assert.Equal((3.5f, 8f), (agent.Speed, agent.Acceleration));
        Assert.Equal(120f * AcaciaMath.Deg2Rad, agent.AngularSpeed);
        Assert.Equal((0.1f, 0.5f), (agent.StoppingDistance, agent.Radius));
        Assert.Equal(50, agent.AvoidancePriority);
        Assert.True(agent.AvoidanceEnabled);
        Assert.True(agent.AutoBraking);
        Assert.Null(agent.Destination);

        agent.AgentTypeId = new NavAgentTypeId(4);
        agent.Speed = 7.25f;
        agent.AngularSpeed = 1f;
        agent.Acceleration = 2f;
        agent.StoppingDistance = 0.25f;
        agent.Radius = 1.25f;
        agent.AvoidancePriority = 99;
        agent.AvoidanceEnabled = false;
        agent.AutoBraking = false;

        // A second wrapper holds nothing of its own, so it can only show the component's values.
        var read = new NavMeshAgent3D(node.Entity);
        Assert.Equal(new NavAgentTypeId(4), read.AgentTypeId);
        Assert.Equal((7.25f, 1f, 2f), (read.Speed, read.AngularSpeed, read.Acceleration));
        Assert.Equal((0.25f, 1.25f, 99), (read.StoppingDistance, read.Radius, read.AvoidancePriority));
        Assert.False(read.AvoidanceEnabled);
        Assert.False(read.AutoBraking);

        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Speed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AngularSpeed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Acceleration = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.StoppingDistance = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Radius = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = 100);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = -1);
        Assert.Equal((7.25f, 99), (agent.Speed, agent.AvoidancePriority));

        Assert.True(agent.SetDestination(new Vector3(3f, 0f, 4f)));
        Assert.Equal(new Vector3(3f, 0f, 4f), agent.Destination);
        Assert.False(agent.Warp(new(500f, 0f, 0f)));
        Assert.Equal(new Vector3(3f, 0f, 4f), agent.Destination);

        var bare = new NavMeshAgent3D(World.CreateNode(NodeDimension.D3).Entity);
        foreach (
            Action call in new Action[]
            {
                () => _ = bare.Speed,
                () => bare.Speed = 1f,
                () => _ = bare.Destination,
                () => _ = bare.HasPath,
                () => _ = bare.Velocity,
                () => _ = bare.RemainingDistance,
                () => _ = bare.Path,
                () => bare.SetDestination(new Vector3(3f, 0f, 4f)),
                () => bare.Warp(new Vector3(3f, 0f, 4f)),
                () => bare.ResetPath(),
            }
        )
            Assert.Equal(NavAgentError.MissingAgent, Assert.Throws<NavAgentException>(call).Error);
    }

    [Fact]
    public void Obstacle2DAndSurface2D_SettingsAreThoseOfTheEngine()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "navmesh obstacle and surface 2D",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        NavMeshObstacle2D obstacle = harness.AddComponent<NavMeshObstacle2D>(node);
        Assert.Equal(ObstacleShape2D.Default, obstacle.Shape);
        Assert.True(obstacle.Carve);
        Assert.Equal(0.1f, obstacle.CarveMoveThreshold);
        obstacle.Shape = ObstacleShape2D.Circle(1.5f);
        obstacle.Carve = false;
        obstacle.CarveMoveThreshold = 0.5f;
        var read = new NavMeshObstacle2D(node.Entity);
        Assert.Equal(ObstacleShape2D.Circle(1.5f), read.Shape);
        Assert.False(read.Carve);
        Assert.Equal(0.5f, read.CarveMoveThreshold);
        obstacle.Shape = ObstacleShape2D.Box(new Vector2(1f, 2f));
        Assert.Equal(new Vector2(1f, 2f), read.Shape.HalfExtents);
        obstacle.Shape = default;
        Assert.Equal(ObstacleShape2D.Default, read.Shape);
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.CarveMoveThreshold = -0.1f);

        NavMeshSurface2D surface = harness.AddComponent<NavMeshSurface2D>(World.CreateNode(NodeDimension.D2));
        Assert.Empty(surface.AgentTypeIds);
        Assert.Null(surface.AreaOverride);
        Assert.True(surface.CollectChildren);
        NavAgentTypeId[] ids = Enumerable.Range(1, 12).Select(id => new NavAgentTypeId((uint)id)).ToArray();
        surface.AgentTypeIds = ids;
        surface.AreaOverride = new NavAreaId(5);
        surface.CollectChildren = false;
        Assert.Equal(ids, surface.AgentTypeIds);
        surface.AgentTypeIds[0] = new NavAgentTypeId(99);
        Assert.Equal(ids, surface.AgentTypeIds);
        Assert.Equal(new NavAreaId(5), surface.AreaOverride);
        Assert.False(surface.CollectChildren);
        surface.AreaOverride = null;
        Assert.Null(surface.AreaOverride);
        Assert.Throws<ArgumentNullException>(() => surface.AgentTypeIds = null!);

        Vector2[] outline = [Vector2.Zero, Vector2.UnitX, Vector2.UnitY];
        surface.Outline = outline;
        Assert.Equal(outline, surface.Outline);
        Assert.Throws<ArgumentNullException>(() => surface.Outline = null!);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Outline = [new(float.NaN, 0f)]);
        Assert.Equal(outline, surface.Outline);

        var bare = new NavMeshObstacle2D(World.CreateNode(NodeDimension.D2).Entity);
        Assert.Equal(
            NavObstacleError.MissingObstacle,
            Assert.Throws<NavObstacleException>(() => bare.Carve = true).Error
        );
    }

    [Fact]
    public void Obstacle3DAndSurface3D_SettingsAreThoseOfTheEngine()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "navmesh obstacle and surface 3D",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D3);
        NavMeshObstacle3D obstacle = harness.AddComponent<NavMeshObstacle3D>(node);
        Assert.Equal(ObstacleShape3D.Default, obstacle.Shape);
        Assert.True(obstacle.Carve);
        Assert.Equal(0.1f, obstacle.CarveMoveThreshold);
        obstacle.Shape = ObstacleShape3D.Cylinder(1.5f, 2f);
        obstacle.Carve = false;
        obstacle.CarveMoveThreshold = 0.5f;
        var read = new NavMeshObstacle3D(node.Entity);
        Assert.Equal(ObstacleShape3D.Cylinder(1.5f, 2f), read.Shape);
        Assert.False(read.Carve);
        Assert.Equal(0.5f, read.CarveMoveThreshold);
        obstacle.Shape = ObstacleShape3D.Box(new Vector3(1f, 2f, 3f));
        Assert.Equal(new Vector3(1f, 2f, 3f), read.Shape.HalfExtents);
        obstacle.Shape = default;
        Assert.Equal(ObstacleShape3D.Default, read.Shape);
        Assert.Throws<ArgumentOutOfRangeException>(() => obstacle.CarveMoveThreshold = -0.1f);

        NavMeshSurface3D surface = harness.AddComponent<NavMeshSurface3D>(World.CreateNode(NodeDimension.D3));
        Assert.Empty(surface.AgentTypeIds);
        Assert.Null(surface.AreaOverride);
        Assert.True(surface.CollectChildren);
        NavAgentTypeId[] ids = Enumerable.Range(1, 12).Select(id => new NavAgentTypeId((uint)id)).ToArray();
        surface.AgentTypeIds = ids;
        surface.AreaOverride = new NavAreaId(5);
        surface.CollectChildren = false;
        Assert.Equal(ids, surface.AgentTypeIds);
        surface.AgentTypeIds[0] = new NavAgentTypeId(99);
        Assert.Equal(ids, surface.AgentTypeIds);
        Assert.Equal(new NavAreaId(5), surface.AreaOverride);
        Assert.False(surface.CollectChildren);
        surface.AreaOverride = null;
        Assert.Null(surface.AreaOverride);
        Assert.Throws<ArgumentNullException>(() => surface.AgentTypeIds = null!);

        var bare = new NavMeshObstacle3D(World.CreateNode(NodeDimension.D3).Entity);
        Assert.Equal(
            NavObstacleError.MissingObstacle,
            Assert.Throws<NavObstacleException>(() => bare.Carve = true).Error
        );
    }

    [Fact]
    public void OffMeshLink_SettingsAreThoseOfTheEngine()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "off-mesh link",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D3);
        OffMeshLink link = harness.AddComponent<OffMeshLink>(node);
        Assert.Equal(NavAreaId.Jump, link.Area);
        Assert.Equal(0.5f, link.Width);
        Assert.Equal(string.Empty, link.Tag);

        link.Start = new Vector3(1f, 2f, 3f);
        link.End = new Vector3(4f, 5f, 6f);
        link.Bidirectional = true;
        link.Area = new NavAreaId(7);
        link.Width = 1.5f;
        link.Tag = "ladder\u00e9";

        var read = new OffMeshLink(node.Entity);
        Assert.Equal(new Vector3(1f, 2f, 3f), read.Start);
        Assert.Equal(new Vector3(4f, 5f, 6f), read.End);
        Assert.True(read.Bidirectional);
        Assert.Equal(new NavAreaId(7), read.Area);
        Assert.Equal(1.5f, read.Width);
        Assert.Equal("ladder\u00e9", read.Tag);

        Assert.Throws<ArgumentOutOfRangeException>(() => link.Start = new Vector3(float.NaN, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => link.Width = 0f);
        Assert.Throws<ArgumentNullException>(() => link.Tag = null!);
        Assert.Equal(1.5f, link.Width);

        var bare = new OffMeshLink(World.CreateNode(NodeDimension.D3).Entity);
        Assert.Equal(OffMeshLinkError.MissingLink, Assert.Throws<OffMeshLinkException>(() => bare.Width = 1f).Error);
    }
}
