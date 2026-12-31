using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Testing;
using Xunit;
using ClothComponent = Acacia.Engine.Cloth.Cloth;

namespace Acacia.Engine.Tests;

// The script harness runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ClothTests
{
    [Fact]
    public void GettersReadTheNativeComponentNotAValueOfTheWrapper()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "Cloth getters",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_cloth_get_stretch_stiffness",
                "acacia_cloth_get_bend_stiffness",
                "acacia_cloth_get_damping",
                "acacia_cloth_get_external_acceleration",
                "acacia_cloth_get_gravity",
                "acacia_cloth_get_use_gravity",
                "acacia_cloth_get_friction",
                "acacia_cloth_get_self_collision_distance",
                "acacia_cloth_get_world_collision_distance",
                "acacia_cloth_get_solver_frequency"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D3);
        ClothComponent written = harness.AddComponent<ClothComponent>(node);

        Assert.Equal(1f, written.StretchStiffness);
        Assert.Equal(0f, written.BendStiffness);
        Assert.Equal(0f, written.Damping);
        Assert.Equal(Vector3.Zero, written.ExternalAcceleration);
        Assert.True(written.UseGravity);
        Assert.Equal(new Vector3(0f, -9.81f, 0f), written.Gravity);
        Assert.Equal(0f, written.Friction);
        Assert.Equal(0f, written.SelfCollisionDistance);
        Assert.Equal(0f, written.WorldCollisionDistance);
        Assert.Equal(10u, written.SolverFrequency);

        written.StretchStiffness = 0.75f;
        written.BendStiffness = 0.5f;
        written.Damping = 0.25f;
        written.ExternalAcceleration = new Vector3(1f, 2f, 3f);
        written.UseGravity = false;
        written.Gravity = new Vector3(0f, -1.62f, 0.5f);
        written.Friction = 0.125f;
        written.SelfCollisionDistance = 0.02f;
        written.WorldCollisionDistance = 0.04f;
        written.SolverFrequency = 24u;

        // A second wrapper of the entity holds nothing of its own, so it can only show the component's values.
        var read = new ClothComponent(node.Entity);
        Assert.Equal(0.75f, read.StretchStiffness);
        Assert.Equal(0.5f, read.BendStiffness);
        Assert.Equal(0.25f, read.Damping);
        Assert.Equal(new Vector3(1f, 2f, 3f), read.ExternalAcceleration);
        Assert.False(read.UseGravity);
        Assert.Equal(new Vector3(0f, -1.62f, 0.5f), read.Gravity);
        Assert.Equal(0.125f, read.Friction);
        Assert.Equal(0.02f, read.SelfCollisionDistance);
        Assert.Equal(0.04f, read.WorldCollisionDistance);
        Assert.Equal(24u, read.SolverFrequency);

        Assert.Throws<ArgumentOutOfRangeException>(() => written.Damping = 1.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => written.SolverFrequency = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => written.Gravity = new Vector3(float.NaN, 0f, 0f));
        Assert.Equal(0.25f, written.Damping);
        Assert.Equal(24u, written.SolverFrequency);
        Assert.Equal(new Vector3(0f, -1.62f, 0.5f), written.Gravity);
    }
}
