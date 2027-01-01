using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

/// <summary>A physics joint that constrains two bodies against each other.</summary>
public sealed partial class Joint3D : Component3D
{
    internal Joint3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>The first body the joint connects.</summary>
    public Entity BodyA
    {
        get => new(ReadJoint().BodyA);
        set => UpdateJoint((ref FfiJoint3D data) => data.BodyA = value.Bits);
    }

    /// <summary>The second body the joint connects.</summary>
    public Entity BodyB
    {
        get => new(ReadJoint().BodyB);
        set => UpdateJoint((ref FfiJoint3D data) => data.BodyB = value.Bits);
    }

    /// <summary>What the joint constrains between the two bodies.</summary>
    /// <exception cref="ArgumentNullException">The value is null.</exception>
    /// <exception cref="ArgumentException">An axis, limit, motor or distance of the value is out of range.</exception>
    public JointKind3D Kind
    {
        get => JointKind3D.FromNative(ReadJoint());
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            // A write into a scratch struct checks the value before the joint is read, so an
            // out-of-range kind fails without a native call.
            FfiJoint3D scratch = default;
            value.WriteTo(ref scratch, nameof(value));
            UpdateJoint((ref FfiJoint3D data) => value.WriteTo(ref data, nameof(value)));
        }
    }

    /// <summary>The anchor point on <see cref="BodyA"/>, in that body's local space.</summary>
    public Vector3 AnchorA
    {
        get => ToVector3(ReadJoint().AnchorA, nameof(AnchorA));
        set
        {
            Vec3 anchor = ToVec3(value, nameof(value));
            UpdateJoint((ref FfiJoint3D data) => data.AnchorA = anchor);
        }
    }

    /// <summary>The anchor point on <see cref="BodyB"/>, in that body's local space.</summary>
    public Vector3 AnchorB
    {
        get => ToVector3(ReadJoint().AnchorB, nameof(AnchorB));
        set
        {
            Vec3 anchor = ToVec3(value, nameof(value));
            UpdateJoint((ref FfiJoint3D data) => data.AnchorB = anchor);
        }
    }

    /// <summary>The force above which the joint breaks, or null for a joint that force never breaks.</summary>
    public float? BreakForce
    {
        get
        {
            FfiJoint3D data = ReadJoint();
            return PhysicsGuards.ReadBoolByte(data.HasBreakForce, nameof(BreakForce)) ? data.BreakForce : null;
        }
        set
        {
            float limit = value is float force ? PhysicsGuards.RequireNonNegative(force, nameof(value)) : 0f;
            UpdateJoint(
                (ref FfiJoint3D data) =>
                {
                    data.HasBreakForce = value.HasValue ? (byte)1 : (byte)0;
                    data.BreakForce = limit;
                }
            );
        }
    }

    /// <summary>The torque above which the joint breaks, or null for a joint that torque never breaks.</summary>
    public float? BreakTorque
    {
        get
        {
            FfiJoint3D data = ReadJoint();
            return PhysicsGuards.ReadBoolByte(data.HasBreakTorque, nameof(BreakTorque)) ? data.BreakTorque : null;
        }
        set
        {
            float limit = value is float torque ? PhysicsGuards.RequireNonNegative(torque, nameof(value)) : 0f;
            UpdateJoint(
                (ref FfiJoint3D data) =>
                {
                    data.HasBreakTorque = value.HasValue ? (byte)1 : (byte)0;
                    data.BreakTorque = limit;
                }
            );
        }
    }

    /// <summary>Whether the two connected bodies collide with each other.</summary>
    public bool EnableCollision
    {
        get => PhysicsGuards.ReadBoolByte(ReadJoint().EnableCollision, nameof(EnableCollision));
        set => UpdateJoint((ref FfiJoint3D data) => data.EnableCollision = value ? (byte)1 : (byte)0);
    }

    /// <summary>
    /// Whether force or torque exceeded a break limit. Only the physics step breaks a joint; writing any
    /// other property of the joint keeps this state.
    /// </summary>
    public bool Broken => PhysicsGuards.ReadBoolByte(ReadJoint().Broken, nameof(Broken));

    private static Vector3 ToVector3(Vec3 value, string name) =>
        PhysicsGuards.RequireFinite(new Vector3(value.X, value.Y, value.Z), name);

    private static Vec3 ToVec3(Vector3 value, string name)
    {
        value = PhysicsGuards.RequireFinite(value, name);
        return new Vec3
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };
    }

    private void UpdateJoint(PhysicsGuards.NativeStructUpdate<FfiJoint3D> update) =>
        PhysicsGuards.UpdateNativeStruct(
            Entity,
            NativeMethods.acacia_joint3d_get,
            NativeMethods.acacia_joint3d_set,
            "Failed to read Joint3D",
            "Failed to write Joint3D",
            update,
            JointException.From
        );

    private FfiJoint3D ReadJoint() =>
        PhysicsGuards.ReadNativeStruct<FfiJoint3D>(
            Entity,
            NativeMethods.acacia_joint3d_get,
            "Failed to read Joint3D",
            JointException.From
        );
}
