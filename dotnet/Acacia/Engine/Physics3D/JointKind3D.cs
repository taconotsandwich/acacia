using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

/// <summary>What a <see cref="Joint3D"/> constrains between its two bodies.</summary>
public abstract record JointKind3D
{
    private JointKind3D() { }

    /// <summary>Locks all relative translation and rotation between the two bodies.</summary>
    public sealed record Fixed : JointKind3D;

    /// <summary>
    /// A hinge: the bodies rotate about a non-zero <paramref name="Axis"/>, with optional angle limits in
    /// radians and an optional motor that drives the angle.
    /// </summary>
    public sealed record Revolute(Vector3 Axis, (float Min, float Max)? Limits = null, JointMotor? Motor = null)
        : JointKind3D;

    /// <summary>
    /// A slider: the bodies translate along a non-zero <paramref name="Axis"/> with rotation locked, with
    /// optional distance limits and an optional motor that drives the offset.
    /// </summary>
    public sealed record Prismatic(Vector3 Axis, (float Min, float Max)? Limits = null, JointMotor? Motor = null)
        : JointKind3D;

    /// <summary>
    /// A ball and socket: the bodies rotate freely about the anchors, within an optional non-negative
    /// swing cone angle and optional twist limits, in radians.
    /// </summary>
    public sealed record Spherical(float? SwingLimit = null, (float Min, float Max)? TwistLimits = null) : JointKind3D;

    /// <summary>Keeps the distance between the anchors within a non-negative range.</summary>
    public sealed record Rope(float MinDistance, float MaxDistance) : JointKind3D;

    /// <summary>A damped spring between the anchors with non-negative rest length, stiffness and damping.</summary>
    public sealed record Spring(float RestLength, float Stiffness, float Damping) : JointKind3D;

    /// <summary>
    /// Write this kind and its fields into <paramref name="data"/>, after the checks the native layer
    /// applies. <paramref name="paramName"/> names the argument that carries the kind.
    /// </summary>
    internal void WriteTo(ref FfiJoint3D data, string paramName)
    {
        data.HasLimits = 0;
        data.HasTwistLimits = 0;
        data.HasMotor = 0;
        switch (this)
        {
            case Fixed:
                data.Kind = FfiJointKind3D.Fixed;
                break;
            case Revolute revolute:
                data.Kind = FfiJointKind3D.Revolute;
                WriteAxis(ref data, revolute.Axis, paramName);
                WriteLimits(ref data, revolute.Limits, paramName);
                WriteMotor(ref data, revolute.Motor, paramName);
                break;
            case Prismatic prismatic:
                data.Kind = FfiJointKind3D.Prismatic;
                WriteAxis(ref data, prismatic.Axis, paramName);
                WriteLimits(ref data, prismatic.Limits, paramName);
                WriteMotor(ref data, prismatic.Motor, paramName);
                break;
            case Spherical spherical:
                data.Kind = FfiJointKind3D.Spherical;
                WriteSwingLimit(ref data, spherical.SwingLimit, paramName);
                WriteTwistLimits(ref data, spherical.TwistLimits, paramName);
                break;
            case Rope rope:
                data.Kind = FfiJointKind3D.Rope;
                data.MinLimit = RuntimeReferenceGuards.RequireNonNegative(
                    rope.MinDistance,
                    Field(paramName, "MinDistance")
                );
                data.MaxLimit = RuntimeReferenceGuards.RequireNonNegative(
                    rope.MaxDistance,
                    Field(paramName, "MaxDistance")
                );
                RequireOrdered(data.MinLimit, data.MaxLimit, "MinDistance", "MaxDistance", paramName);
                break;
            case Spring spring:
                data.Kind = FfiJointKind3D.Spring;
                data.RestLength = RuntimeReferenceGuards.RequireNonNegative(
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
    internal static JointKind3D FromNative(in FfiJoint3D data)
    {
        switch (data.Kind)
        {
            case FfiJointKind3D.Fixed:
                return new Fixed();
            case FfiJointKind3D.Revolute:
                return new Revolute(ToVector3(data.Axis), ReadLimits(data), ReadMotor(data));
            case FfiJointKind3D.Prismatic:
                return new Prismatic(ToVector3(data.Axis), ReadLimits(data), ReadMotor(data));
            case FfiJointKind3D.Spherical:
                bool hasSwing = PhysicsGuards.ReadBoolByte(data.HasLimits, "Joint3D swing limit flag");
                bool hasTwist = PhysicsGuards.ReadBoolByte(data.HasTwistLimits, "Joint3D twist limit flag");
                return new Spherical(hasSwing ? data.MaxLimit : null, hasTwist ? (data.TwistMin, data.TwistMax) : null);
            case FfiJointKind3D.Rope:
                return new Rope(data.MinLimit, data.MaxLimit);
            case FfiJointKind3D.Spring:
                return new Spring(data.RestLength, data.Stiffness, data.Damping);
            default:
                throw new InvalidOperationException($"Native joint kind {(byte)data.Kind} is unknown.");
        }
    }

    private static string Field(string paramName, string field) => $"{paramName}.{field}";

    private static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);

    private static void RequireOrdered(float min, float max, string minField, string maxField, string paramName)
    {
        if (min > max)
            throw new ArgumentException(
                $"{Field(paramName, minField)} must not exceed {Field(paramName, maxField)}.",
                Field(paramName, minField)
            );
    }

    private static void WriteAxis(ref FfiJoint3D data, Vector3 axis, string paramName)
    {
        axis = PhysicsGuards.RequireNonZero(axis, Field(paramName, "Axis"));
        data.Axis = new Vec3
        {
            X = axis.X,
            Y = axis.Y,
            Z = axis.Z,
        };
    }

    private static void WriteLimits(ref FfiJoint3D data, (float Min, float Max)? limits, string paramName)
    {
        if (limits is not (float min, float max))
            return;
        data.HasLimits = 1;
        data.MinLimit = RuntimeReferenceGuards.RequireFinite(min, Field(paramName, "Limits.Min"));
        data.MaxLimit = RuntimeReferenceGuards.RequireFinite(max, Field(paramName, "Limits.Max"));
        RequireOrdered(min, max, "Limits.Min", "Limits.Max", paramName);
    }

    private static void WriteSwingLimit(ref FfiJoint3D data, float? swingLimit, string paramName)
    {
        if (swingLimit is not float swing)
            return;
        data.HasLimits = 1;
        data.MaxLimit = RuntimeReferenceGuards.RequireNonNegative(swing, Field(paramName, "SwingLimit"));
    }

    private static void WriteTwistLimits(ref FfiJoint3D data, (float Min, float Max)? twistLimits, string paramName)
    {
        if (twistLimits is not (float min, float max))
            return;
        data.HasTwistLimits = 1;
        data.TwistMin = RuntimeReferenceGuards.RequireFinite(min, Field(paramName, "TwistLimits.Min"));
        data.TwistMax = RuntimeReferenceGuards.RequireFinite(max, Field(paramName, "TwistLimits.Max"));
        RequireOrdered(min, max, "TwistLimits.Min", "TwistLimits.Max", paramName);
    }

    private static void WriteMotor(ref FfiJoint3D data, JointMotor? motor, string paramName)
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

    private static (float, float)? ReadLimits(in FfiJoint3D data) =>
        PhysicsGuards.ReadBoolByte(data.HasLimits, "Joint3D limit flag") ? (data.MinLimit, data.MaxLimit) : null;

    private static JointMotor? ReadMotor(in FfiJoint3D data) =>
        PhysicsGuards.ReadBoolByte(data.HasMotor, "Joint3D motor flag")
            ? new JointMotor(
                data.MotorTargetVelocity,
                data.MotorTargetPosition,
                data.MotorStiffness,
                data.MotorDamping,
                data.MotorMaxForce
            )
            : null;
}
