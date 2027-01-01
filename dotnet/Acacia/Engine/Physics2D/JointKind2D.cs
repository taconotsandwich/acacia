using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

/// <summary>What a <see cref="Joint2D"/> constrains between its two bodies.</summary>
public abstract record JointKind2D
{
    private JointKind2D() { }

    /// <summary>Locks all relative translation and rotation between the two bodies.</summary>
    public sealed record Fixed : JointKind2D;

    /// <summary>
    /// A hinge: the bodies are pinned at the anchors and rotate freely in the plane, with optional angle
    /// limits in radians and an optional motor that drives the angle.
    /// </summary>
    public sealed record Revolute((float Min, float Max)? Limits = null, JointMotor? Motor = null) : JointKind2D;

    /// <summary>
    /// A slider: the bodies translate along a non-zero <paramref name="Axis"/> in body-local space with
    /// rotation locked, with optional distance limits and an optional motor that drives the offset.
    /// </summary>
    public sealed record Prismatic(Vector2 Axis, (float Min, float Max)? Limits = null, JointMotor? Motor = null)
        : JointKind2D;

    /// <summary>Keeps the anchors at most a positive distance apart and leaves them free within it.</summary>
    public sealed record Distance(float MaxDistance) : JointKind2D;

    /// <summary>
    /// A damped spring between the anchors with a positive rest length and non-negative stiffness and damping.
    /// </summary>
    public sealed record Spring(float RestLength, float Stiffness, float Damping) : JointKind2D;

    /// <summary>
    /// Write this kind and its fields into <paramref name="data"/>, after the checks the native layer
    /// applies. <paramref name="paramName"/> names the argument that carries the kind.
    /// </summary>
    internal void WriteTo(ref FfiJoint2D data, string paramName)
    {
        data.HasLimits = 0;
        data.HasMotor = 0;
        switch (this)
        {
            case Fixed:
                data.Kind = FfiJointKind2D.Fixed;
                break;
            case Revolute revolute:
                data.Kind = FfiJointKind2D.Revolute;
                WriteLimits(ref data, revolute.Limits, paramName);
                WriteMotor(ref data, revolute.Motor, paramName);
                break;
            case Prismatic prismatic:
                data.Kind = FfiJointKind2D.Prismatic;
                Vector2 axis = PhysicsGuards.RequireNonZero(prismatic.Axis, Field(paramName, "Axis"));
                data.Axis = new Vec2 { X = axis.X, Y = axis.Y };
                WriteLimits(ref data, prismatic.Limits, paramName);
                WriteMotor(ref data, prismatic.Motor, paramName);
                break;
            case Distance distance:
                data.Kind = FfiJointKind2D.Distance;
                data.MaxLimit = RuntimeReferenceGuards.RequirePositive(
                    distance.MaxDistance,
                    Field(paramName, "MaxDistance")
                );
                break;
            case Spring spring:
                data.Kind = FfiJointKind2D.Spring;
                data.RestLength = RuntimeReferenceGuards.RequirePositive(
                    spring.RestLength,
                    Field(paramName, "RestLength")
                );
                data.Stiffness = RuntimeReferenceGuards.RequireNonNegative(
                    spring.Stiffness,
                    Field(paramName, "Stiffness")
                );
                data.Damping = RuntimeReferenceGuards.RequireNonNegative(spring.Damping, Field(paramName, "Damping"));
                break;
        }
    }

    /// <summary>The kind the native physics layer reported in <paramref name="data"/>.</summary>
    internal static JointKind2D FromNative(in FfiJoint2D data) =>
        data.Kind switch
        {
            FfiJointKind2D.Fixed => new Fixed(),
            FfiJointKind2D.Revolute => new Revolute(ReadLimits(data), ReadMotor(data)),
            FfiJointKind2D.Prismatic => new Prismatic(
                new Vector2(data.Axis.X, data.Axis.Y),
                ReadLimits(data),
                ReadMotor(data)
            ),
            FfiJointKind2D.Distance => new Distance(data.MaxLimit),
            FfiJointKind2D.Spring => new Spring(data.RestLength, data.Stiffness, data.Damping),
            _ => throw new InvalidOperationException($"Native joint kind {(byte)data.Kind} is unknown."),
        };

    private static string Field(string paramName, string field) => $"{paramName}.{field}";

    private static void WriteLimits(ref FfiJoint2D data, (float Min, float Max)? limits, string paramName)
    {
        if (limits is not (float min, float max))
            return;
        data.HasLimits = 1;
        data.MinLimit = RuntimeReferenceGuards.RequireFinite(min, Field(paramName, "Limits.Min"));
        data.MaxLimit = RuntimeReferenceGuards.RequireFinite(max, Field(paramName, "Limits.Max"));
        if (min > max)
            throw new ArgumentException(
                $"{Field(paramName, "Limits.Min")} must not exceed {Field(paramName, "Limits.Max")}.",
                Field(paramName, "Limits.Min")
            );
    }

    private static void WriteMotor(ref FfiJoint2D data, JointMotor? motor, string paramName)
    {
        if (motor is not JointMotor value)
            return;
        data.HasMotor = 1;
        data.MotorTargetVelocity = RuntimeReferenceGuards.RequireFinite(
            value.TargetVelocity,
            Field(paramName, "Motor.TargetVelocity")
        );
        data.MotorTargetPosition = RuntimeReferenceGuards.RequireFinite(
            value.TargetPosition,
            Field(paramName, "Motor.TargetPosition")
        );
        data.MotorStiffness = RuntimeReferenceGuards.RequireNonNegative(
            value.Stiffness,
            Field(paramName, "Motor.Stiffness")
        );
        data.MotorDamping = RuntimeReferenceGuards.RequireNonNegative(value.Damping, Field(paramName, "Motor.Damping"));
        data.MotorMaxForce = RuntimeReferenceGuards.RequireNonNegative(
            value.MaxForce,
            Field(paramName, "Motor.MaxForce")
        );
    }

    private static (float, float)? ReadLimits(in FfiJoint2D data) =>
        PhysicsGuards.ReadBoolByte(data.HasLimits, "Joint2D limit flag") ? (data.MinLimit, data.MaxLimit) : null;

    private static JointMotor? ReadMotor(in FfiJoint2D data) =>
        PhysicsGuards.ReadBoolByte(data.HasMotor, "Joint2D motor flag")
            ? new JointMotor(
                data.MotorTargetVelocity,
                data.MotorTargetPosition,
                data.MotorStiffness,
                data.MotorDamping,
                data.MotorMaxForce
            )
            : null;
}
