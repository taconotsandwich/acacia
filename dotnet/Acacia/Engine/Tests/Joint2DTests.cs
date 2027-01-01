using System.Numerics;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Joint2D"/> checks a kind, an anchor and a break limit in managed code before any native call,
/// so the rejection cases run without a native world. With a built runtime, every
/// <see cref="JointKind2D"/> variant reads back from a joint unchanged, and only the physics step breaks a
/// joint.
/// </summary>
public class Joint2DTests
{
    private static Entity TestEntity(ulong bits) => new Entity(bits);

    /// <summary>A valid kind of every variant, with and without its optional parts.</summary>
    public static TheoryData<JointKind2D> EveryKind() =>
        new()
        {
            new JointKind2D.Fixed(),
            new JointKind2D.Revolute(),
            new JointKind2D.Revolute((-0.5f, 1.25f), new JointMotor(2f, 0.5f, 10f, 1f, 50f)),
            new JointKind2D.Prismatic(Vector2.UnitX, (-1f, 2f)),
            new JointKind2D.Prismatic(new Vector2(1f, 1f), Motor: new JointMotor(-1f, 0.25f, 0f, 0.5f)),
            new JointKind2D.Distance(3f),
            new JointKind2D.Spring(1.5f, 20f, 0.5f),
        };

    /// <summary>A kind of each variant that breaks one native rule, and the field the rejection names.</summary>
    public static TheoryData<JointKind2D, string> RejectedKinds() =>
        new()
        {
            { new JointKind2D.Revolute((1f, -1f)), "value.Limits.Min" },
            { new JointKind2D.Revolute((0f, float.PositiveInfinity)), "value.Limits.Max" },
            { new JointKind2D.Revolute(Motor: new JointMotor(0f, float.NaN, 0f, 0f)), "value.Motor.TargetPosition" },
            { new JointKind2D.Revolute(Motor: new JointMotor(0f, 0f, 0f, -1f)), "value.Motor.Damping" },
            { new JointKind2D.Revolute(Motor: new JointMotor(0f, 0f, 0f, 0f, -1f)), "value.Motor.MaxForce" },
            { new JointKind2D.Prismatic(Vector2.Zero), "value.Axis" },
            { new JointKind2D.Distance(0f), "value.MaxDistance" },
            { new JointKind2D.Spring(0f, 1f, 1f), "value.RestLength" },
            { new JointKind2D.Spring(1f, -1f, 1f), "value.Stiffness" },
        };

    [Fact]
    public void Kind_RejectsNull()
    {
        var joint = new Joint2D(TestEntity(501));

        ArgumentNullException error = Assert.Throws<ArgumentNullException>(() => joint.Kind = null!);

        Assert.Equal("value", error.ParamName);
    }

    [Theory]
    [MemberData(nameof(RejectedKinds))]
    public void Kind_RejectsAKindTheNativeLayerRefuses(JointKind2D kind, string field)
    {
        var joint = new Joint2D(TestEntity(502));

        ArgumentException error = Assert.ThrowsAny<ArgumentException>(() => joint.Kind = kind);

        Assert.Equal(field, error.ParamName);
    }

    [Fact]
    public void Joint_RejectsInvalidAnchorsAndBreakLimitsBeforeNativeCall()
    {
        var joint = new Joint2D(TestEntity(503));

        Assert.Throws<ArgumentOutOfRangeException>(() => joint.AnchorA = new Vector2(float.NaN, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => joint.AnchorB = new Vector2(0f, float.NegativeInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => joint.BreakForce = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => joint.BreakTorque = -1f);
    }

    [Fact]
    public void Broken_HasNoSetter()
    {
        Assert.Null(typeof(Joint2D).GetProperty(nameof(Joint2D.Broken))!.SetMethod);
    }

    [Fact]
    public void Kinds_WithTheSameContentAreEqual()
    {
        Assert.Equal(new JointKind2D.Fixed(), new JointKind2D.Fixed());
        Assert.Equal(new JointKind2D.Distance(2f), new JointKind2D.Distance(2f));
        Assert.NotEqual(new JointKind2D.Revolute(), new JointKind2D.Revolute((0f, 1f)));
        Assert.NotEqual<JointKind2D>(new JointKind2D.Fixed(), new JointKind2D.Revolute());
    }

    [Theory]
    [MemberData(nameof(EveryKind))]
    public void EveryKind_RoundTripsThroughAJoint(JointKind2D kind)
    {
        if (!HasJointWorld())
            return;

        WithWorld(() =>
        {
            Joint2D joint = AttachJoint();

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
            Joint2D joint = AttachJoint();
            Entity bodyA = NativeMethods.acacia_entity_create();
            Entity bodyB = NativeMethods.acacia_entity_create();

            Assert.Equal(new JointKind2D.Fixed(), joint.Kind);
            Assert.Null(joint.BreakForce);
            Assert.Null(joint.BreakTorque);
            Assert.False(joint.Broken);

            joint.BodyA = bodyA;
            joint.BodyB = bodyB;
            joint.AnchorA = new Vector2(1f, 2f);
            joint.AnchorB = new Vector2(-1f, 0.5f);
            joint.BreakForce = 100f;
            joint.BreakTorque = 25f;
            joint.EnableCollision = true;

            Assert.Equal(bodyA, joint.BodyA);
            Assert.Equal(bodyB, joint.BodyB);
            Assert.Equal(new Vector2(1f, 2f), joint.AnchorA);
            Assert.Equal(new Vector2(-1f, 0.5f), joint.AnchorB);
            Assert.Equal(100f, joint.BreakForce);
            Assert.Equal(25f, joint.BreakTorque);
            Assert.True(joint.EnableCollision);

            joint.BreakTorque = null;

            Assert.Equal(100f, joint.BreakForce);
            Assert.Null(joint.BreakTorque);
        });
    }

    [Fact]
    public void Broken_IsSetOnlyByThePhysicsStepAndSurvivesWrites()
    {
        if (!HasJointWorld("acacia_physics2d_test_world_break_joint"))
            return;

        WithWorld(() =>
        {
            Joint2D joint = AttachJoint();

            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics2d_test_world_break_joint(joint.Entity));
            Assert.True(joint.Broken);

            joint.EnableCollision = true;
            joint.Kind = new JointKind2D.Distance(1f);

            Assert.True(joint.Broken);
        });
    }

    private static Joint2D AttachJoint()
    {
        Entity entity = NativeMethods.acacia_entity_create();
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics2d_test_world_attach_joint(entity));
        return new Joint2D(entity);
    }

    private static bool HasJointWorld(params string[] exports) =>
        NativeFfiFixture.IsAvailable(
            "physics2d.joint",
            [
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_entity_create",
                "acacia_physics2d_test_world_attach_joint",
                "acacia_joint2d_get",
                "acacia_joint2d_set",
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
