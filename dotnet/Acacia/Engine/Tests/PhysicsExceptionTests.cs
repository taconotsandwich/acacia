using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Cloth;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Acacia.Testing;
using Xunit;
using ClothComponent = Acacia.Engine.Cloth.Cloth;

namespace Acacia.Engine.Tests;

// The script harness runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class PhysicsExceptionTests
{
    [Fact]
    public void ANodeWithoutThePhysicsComponentGivesTheExceptionOfThatComponent()
    {
        if (!NativeFfiFixture.IsAvailable("physics errors", "acacia_script_harness_install"))
            return;
        using var harness = new ScriptHarness();
        Entity flat = World.CreateNode(NodeDimension.D2).Entity;
        Entity solid = World.CreateNode(NodeDimension.D3).Entity;

        foreach (
            Action call in new Action[]
            {
                () => _ = new Rigidbody2D(flat).GravityScale,
                () => new Rigidbody2D(flat).GravityScale = 2f,
                () => _ = Rigidbody2D.Of(flat),
                () => _ = new Rigidbody3D(solid).GravityScale,
                () => new Rigidbody3D(solid).GravityScale = 2f,
            }
        )
            Assert.Equal(RigidbodyError.MissingRigidbody, Assert.Throws<RigidbodyException>(call).Error);

        foreach (
            Action call in new Action[]
            {
                () => _ = new Collider2D(flat).Friction,
                () => new Collider2D(flat).Friction = 0.5f,
                () => _ = new Collider3D(solid).Friction,
                () => new Collider3D(solid).Friction = 0.5f,
            }
        )
            Assert.Equal(ColliderError.MissingCollider, Assert.Throws<ColliderException>(call).Error);

        foreach (
            Action call in new Action[]
            {
                () => _ = new Joint2D(flat).AnchorA,
                () => new Joint2D(flat).BreakForce = 1f,
                () => _ = new Joint3D(solid).AnchorA,
                () => new Joint3D(solid).BreakForce = 1f,
            }
        )
            Assert.Equal(JointError.MissingJoint, Assert.Throws<JointException>(call).Error);

        foreach (
            Action call in new Action[]
            {
                () => new CharacterController2D(flat).SkinWidth = 0.1f,
                () => new CharacterController3D(solid).SkinWidth = 0.1f,
            }
        )
            Assert.Equal(
                CharacterControllerError.MissingController,
                Assert.Throws<CharacterControllerException>(call).Error
            );

        Assert.Equal(
            ClothConfigError.MissingCloth,
            Assert.Throws<ClothConfigException>(() => new ClothComponent(solid).Damping = 0.5f).Error
        );
    }

    [Fact]
    public void AnUnsetMotorHasNoForceLimit()
    {
        Assert.Equal(float.MaxValue, default(JointMotor).MaxForce);
        Assert.Equal(new JointMotor(0f, 0f, 0f, 0f), default);
        Assert.Equal(0f, (default(JointMotor) with { MaxForce = 0f }).MaxForce);
    }

    [Fact]
    public void ASkinningCoefficientRefusesValuesThatAreNotFiniteAndNonNegative()
    {
        ClothSkinningCoefficient pinned = default;
        Assert.Equal((0f, 0f), (pinned.MaxDistance, pinned.CollisionSphereDistance));
        ClothSkinningCoefficient loose = pinned with { MaxDistance = 2f };
        Assert.Equal((2f, 0f), (loose.MaxDistance, loose.CollisionSphereDistance));
        Assert.Throws<ArgumentOutOfRangeException>(() => new ClothSkinningCoefficient(-1f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => pinned with { CollisionSphereDistance = float.NaN });
    }
}
