using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

/// <summary>A 2D physics joint that constrains two bodies against each other.</summary>
public sealed partial class Joint2D : Component2D
{
    internal Joint2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>The first body the joint connects.</summary>
    public Entity BodyA
    {
        get => new(ReadJoint().BodyA);
        set => UpdateJoint((ref FfiJoint2D data) => data.BodyA = value.Bits);
    }

    /// <summary>The second body the joint connects.</summary>
    public Entity BodyB
    {
        get => new(ReadJoint().BodyB);
        set => UpdateJoint((ref FfiJoint2D data) => data.BodyB = value.Bits);
    }

    /// <summary>What the joint constrains between the two bodies.</summary>
    /// <exception cref="ArgumentNullException">The value is null.</exception>
    /// <exception cref="ArgumentException">An axis, limit, motor or distance of the value is out of range.</exception>
    public JointKind2D Kind
    {
        get => JointKind2D.FromNative(ReadJoint());
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            // A write into a scratch struct checks the value before the joint is read, so an
            // out-of-range kind fails without a native call.
            FfiJoint2D scratch = default;
            value.WriteTo(ref scratch, nameof(value));
            UpdateJoint((ref FfiJoint2D data) => value.WriteTo(ref data, nameof(value)));
        }
    }

    /// <summary>The anchor point on <see cref="BodyA"/>, in that body's local space.</summary>
    public Vector2 AnchorA
    {
        get => ToVector2(ReadJoint().AnchorA, nameof(AnchorA));
        set
        {
            Vec2 anchor = ToVec2(value, nameof(value));
            UpdateJoint((ref FfiJoint2D data) => data.AnchorA = anchor);
        }
    }

    /// <summary>The anchor point on <see cref="BodyB"/>, in that body's local space.</summary>
    public Vector2 AnchorB
    {
        get => ToVector2(ReadJoint().AnchorB, nameof(AnchorB));
        set
        {
            Vec2 anchor = ToVec2(value, nameof(value));
            UpdateJoint((ref FfiJoint2D data) => data.AnchorB = anchor);
        }
    }

    /// <summary>The force above which the joint breaks, or null for a joint that force never breaks.</summary>
    public float? BreakForce
    {
        get
        {
            FfiJoint2D data = ReadJoint();
            return PhysicsGuards.ReadBoolByte(data.HasBreakForce, nameof(BreakForce)) ? data.BreakForce : null;
        }
        set
        {
            float limit = value is float force ? PhysicsGuards.RequireNonNegative(force, nameof(value)) : 0f;
            UpdateJoint(
                (ref FfiJoint2D data) =>
                {
                    data.HasBreakForce = value.HasValue ? (byte)1 : (byte)0;
                    data.BreakForce = limit;
                }
            );
        }
    }

    /// <summary>
    /// The torque above which the joint breaks, or null for a joint that torque never breaks.
    /// </summary>
    public float? BreakTorque
    {
        get
        {
            FfiJoint2D data = ReadJoint();
            return PhysicsGuards.ReadBoolByte(data.HasBreakTorque, nameof(BreakTorque)) ? data.BreakTorque : null;
        }
        set
        {
            float limit = value is float torque ? PhysicsGuards.RequireNonNegative(torque, nameof(value)) : 0f;
            UpdateJoint(
                (ref FfiJoint2D data) =>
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
        set => UpdateJoint((ref FfiJoint2D data) => data.EnableCollision = value ? (byte)1 : (byte)0);
    }

    /// <summary>
    /// Whether force or torque exceeded a break limit. Only the physics step breaks a joint; writing any
    /// other property of the joint keeps this state.
    /// </summary>
    public bool Broken => PhysicsGuards.ReadBoolByte(ReadJoint().Broken, nameof(Broken));

    private static Vector2 ToVector2(Vec2 value, string name) =>
        PhysicsGuards.RequireFinite(new Vector2(value.X, value.Y), name);

    private static Vec2 ToVec2(Vector2 value, string name)
    {
        value = PhysicsGuards.RequireFinite(value, name);
        return new Vec2 { X = value.X, Y = value.Y };
    }

    private void UpdateJoint(PhysicsGuards.NativeStructUpdate<FfiJoint2D> update) =>
        PhysicsGuards.UpdateNativeStruct(
            Entity,
            NativeMethods.acacia_joint2d_get,
            NativeMethods.acacia_joint2d_set,
            "Failed to read Joint2D",
            "Failed to write Joint2D",
            update,
            JointException.From
        );

    private FfiJoint2D ReadJoint() =>
        PhysicsGuards.ReadNativeStruct<FfiJoint2D>(
            Entity,
            NativeMethods.acacia_joint2d_get,
            "Failed to read Joint2D",
            JointException.From
        );
}
