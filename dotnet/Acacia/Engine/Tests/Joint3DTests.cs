using System.Numerics;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Joint3D"/> checks a kind, an anchor and a break limit in managed code before any native call,
/// so the rejection cases run without a native world. With a built runtime, every
/// <see cref="JointKind3D"/> variant reads back from a joint unchanged, and only the physics step breaks a
/// joint.
/// </summary>
public class Joint3DTests
{
    private static Entity TestEntity(ulong bits) => new Entity(bits);

    /// <summary>A valid kind of every variant, with and without its optional parts.</summary>
    public static TheoryData<JointKind3D> EveryKind() =>
        new()
        {
            new JointKind3D.Fixed(),
            new JointKind3D.Revolute(Vector3.UnitY),
            new JointKind3D.Revolute(Vector3.UnitX, (-0.5f, 1.25f), new JointMotor(2f, 0.5f, 10f, 1f, 50f)),
            new JointKind3D.Prismatic(Vector3.UnitZ, (-1f, 2f)),
            new JointKind3D.Prismatic(new Vector3(0f, 1f, 1f), Motor: new JointMotor(-1f, 0.25f, 0f, 0.5f)),
            new JointKind3D.Spherical(),
            new JointKind3D.Spherical(0.75f, (-0.25f, 0.5f)),
            new JointKind3D.Rope(0.5f, 3f),
            new JointKind3D.Spring(1.5f, 20f, 0.5f),
        };

    /// <summary>A kind of each variant that breaks one native rule, and the field the rejection names.</summary>
    public static TheoryData<JointKind3D, string> RejectedKinds() =>
        new()
        {
            { new JointKind3D.Revolute(Vector3.Zero), "value.Axis" },
            { new JointKind3D.Revolute(Vector3.UnitY, (1f, -1f)), "value.Limits.Min" },
            { new JointKind3D.Revolute(Vector3.UnitY, (float.NaN, 1f)), "value.Limits.Min" },
            {
                new JointKind3D.Revolute(Vector3.UnitY, Motor: new JointMotor(float.NaN, 0f, 0f, 0f)),
                "value.Motor.TargetVelocity"
            },
            {
                new JointKind3D.Prismatic(Vector3.UnitY, Motor: new JointMotor(0f, 0f, -1f, 0f)),
                "value.Motor.Stiffness"
            },
            {
                new JointKind3D.Prismatic(Vector3.UnitY, Motor: new JointMotor(0f, 0f, 0f, 0f, -1f)),
                "value.Motor.MaxForce"
            },
            { new JointKind3D.Prismatic(new Vector3(float.NaN, 1f, 0f)), "value.Axis" },
            { new JointKind3D.Spherical(-0.1f), "value.SwingLimit" },
            { new JointKind3D.Spherical(TwistLimits: (0.5f, 0.1f)), "value.TwistLimits.Min" },
            { new JointKind3D.Rope(-1f, 1f), "value.MinDistance" },
            { new JointKind3D.Rope(2f, 1f), "value.MinDistance" },
            { new JointKind3D.Spring(-1f, 1f, 1f), "value.RestLength" },
            { new JointKind3D.Spring(1f, 1f, float.PositiveInfinity), "value.Damping" },
        };

    [Fact]
    public void Kind_RejectsNull()
    {
        var joint = new Joint3D(TestEntity(301));

        ArgumentNullException error = Assert.Throws<ArgumentNullException>(() => joint.Kind = null!);

        Assert.Equal("value", error.ParamName);
    }

    [Theory]
    [MemberData(nameof(RejectedKinds))]
    public void Kind_RejectsAKindTheNativeLayerRefuses(JointKind3D kind, string field)
    {
        var joint = new Joint3D(TestEntity(302));

        ArgumentException error = Assert.ThrowsAny<ArgumentException>(() => joint.Kind = kind);

        Assert.Equal(field, error.ParamName);
    }

    [Fact]
    public void Joint_RejectsInvalidAnchorsAndBreakLimitsBeforeNativeCall()
    {
        var joint = new Joint3D(TestEntity(303));

        Assert.Throws<ArgumentOutOfRangeException>(() => joint.AnchorA = new Vector3(float.NaN, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => joint.AnchorB = new Vector3(0f, float.PositiveInfinity, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => joint.BreakForce = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => joint.BreakTorque = float.NaN);
    }

    [Fact]
    public void Broken_HasNoSetter()
    {
        Assert.Null(typeof(Joint3D).GetProperty(nameof(Joint3D.Broken))!.SetMethod);
    }

    [Fact]
    public void Kinds_WithTheSameContentAreEqual()
    {
        Assert.Equal(new JointKind3D.Fixed(), new JointKind3D.Fixed());
        Assert.Equal(
            new JointKind3D.Revolute(Vector3.UnitY, (0f, 1f), new JointMotor(1f, 0f, 2f, 3f)),
            new JointKind3D.Revolute(Vector3.UnitY, (0f, 1f), new JointMotor(1f, 0f, 2f, 3f))
        );
        Assert.NotEqual(new JointKind3D.Revolute(Vector3.UnitY), new JointKind3D.Revolute(Vector3.UnitY, (0f, 1f)));
        Assert.NotEqual<JointKind3D>(new JointKind3D.Revolute(Vector3.UnitY), new JointKind3D.Prismatic(Vector3.UnitY));
        Assert.Equal(float.MaxValue, new JointMotor(0f, 0f, 0f, 0f).MaxForce);
    }

    [Theory]
    [MemberData(nameof(EveryKind))]
    public void EveryKind_RoundTripsThroughAJoint(JointKind3D kind)
    {
        if (!HasJointWorld())
            return;

        WithWorld(() =>
        {
            Joint3D joint = AttachJoint();

            joint.Kind = kind;

            Assert.Equal(kind, joint.Kind);
        });
    }

    [Fact]
    public void Joint_StartsFixedAndUnbreakableAndRoundTripsItsFields()
    {
        if (!HasJointWorld())
            return;

        WithWorld(() =>
        {
            Joint3D joint = AttachJoint();
            Entity bodyA = NativeMethods.acacia_entity_create();
            Entity bodyB = NativeMethods.acacia_entity_create();

            Assert.Equal(new JointKind3D.Fixed(), joint.Kind);
            Assert.Null(joint.BreakForce);
            Assert.Null(joint.BreakTorque);
            Assert.False(joint.Broken);

            joint.BodyA = bodyA;
            joint.BodyB = bodyB;
            joint.AnchorA = new Vector3(1f, 2f, 3f);
            joint.AnchorB = new Vector3(-1f, 0f, 0.5f);
            joint.BreakForce = 100f;
            joint.BreakTorque = 0f;
            joint.EnableCollision = true;

            Assert.Equal(bodyA, joint.BodyA);
            Assert.Equal(bodyB, joint.BodyB);
            Assert.Equal(new Vector3(1f, 2f, 3f), joint.AnchorA);
            Assert.Equal(new Vector3(-1f, 0f, 0.5f), joint.AnchorB);
            Assert.Equal(100f, joint.BreakForce);
            Assert.Equal(0f, joint.BreakTorque);
            Assert.True(joint.EnableCollision);

            joint.BreakForce = null;

            Assert.Null(joint.BreakForce);
            Assert.Equal(0f, joint.BreakTorque);
        });
    }

    [Fact]
    public void Broken_IsSetOnlyByThePhysicsStepAndSurvivesWrites()
    {
        if (!HasJointWorld("acacia_physics3d_test_world_break_joint"))
            return;

        WithWorld(() =>
        {
            Joint3D joint = AttachJoint();

            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics3d_test_world_break_joint(joint.Entity));
            Assert.True(joint.Broken);

            joint.EnableCollision = true;
            joint.Kind = new JointKind3D.Rope(0f, 1f);

            Assert.True(joint.Broken);
        });
    }

    private static Joint3D AttachJoint()
    {
        Entity entity = NativeMethods.acacia_entity_create();
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics3d_test_world_attach_joint(entity));
        return new Joint3D(entity);
    }

    private static bool HasJointWorld(params string[] exports) =>
        NativeFfiFixture.IsAvailable(
            "physics3d.joint",
            [
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_entity_create",
                "acacia_physics3d_test_world_attach_joint",
                "acacia_joint3d_get",
                "acacia_joint3d_set",
                "acacia_error_get_last",
                "acacia_error_clear",
                .. exports,
            ]
        );

    private static void WithWorld(Action action)
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
