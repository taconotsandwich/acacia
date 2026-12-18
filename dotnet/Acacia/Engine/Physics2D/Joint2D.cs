using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>Base class for all 2D physics joints connecting two bodies. Mirrors <c>Joint3D</c>.</summary>
public abstract partial class Joint2D : Component2D
{
    internal Joint2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>The entity connected to this joint.</summary>
    public EntityRef ConnectedBody
    {
        get => new(new Entity { Bits = ReadJoint().ConnectedEntity });
        set
        {
            FfiJoint2D data = ReadJoint();
            data.ConnectedEntity = value.Inner.Bits;
            WriteJoint(data);
        }
    }

    /// <summary>The anchor point on the local body in local space.</summary>
    public Vector2 AnchorA
    {
        get
        {
            FfiJoint2D data = ReadJoint();
            var value = new Vector2(data.AnchorAX, data.AnchorAY);
            PhysicsGuards.RequireFinite(value, nameof(AnchorA));
            return value;
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            FfiJoint2D data = ReadJoint();
            data.AnchorAX = value.X;
            data.AnchorAY = value.Y;
            WriteJoint(data);
        }
    }

    /// <summary>The anchor point on the connected body in local space.</summary>
    public Vector2 AnchorB
    {
        get
        {
            FfiJoint2D data = ReadJoint();
            var value = new Vector2(data.AnchorBX, data.AnchorBY);
            PhysicsGuards.RequireFinite(value, nameof(AnchorB));
            return value;
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            FfiJoint2D data = ReadJoint();
            data.AnchorBX = value.X;
            data.AnchorBY = value.Y;
            WriteJoint(data);
        }
    }

    /// <summary>The force threshold at which this joint breaks. <c>float.MaxValue</c> means unbreakable.</summary>
    public float BreakForce
    {
        get => PhysicsGuards.RequireNonNegative(ReadJoint().BreakForce, nameof(BreakForce));
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiJoint2D data = ReadJoint();
            data.BreakForce = value;
            WriteJoint(data);
        }
    }

    /// <summary>The torque threshold at which this joint breaks. <c>float.MaxValue</c> means unbreakable.</summary>
    public float BreakTorque
    {
        get => PhysicsGuards.RequireNonNegative(ReadJoint().BreakTorque, nameof(BreakTorque));
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiJoint2D data = ReadJoint();
            data.BreakTorque = value;
            WriteJoint(data);
        }
    }

    /// <summary>Whether connected bodies should collide with each other.</summary>
    public bool CollideConnected
    {
        get => PhysicsGuards.ReadBoolByte(ReadJoint().EnableCollision, nameof(CollideConnected));
        set
        {
            FfiJoint2D data = ReadJoint();
            data.EnableCollision = value ? (byte)1 : (byte)0;
            WriteJoint(data);
        }
    }

    private protected void UpdateJoint(PhysicsGuards.NativeStructUpdate<FfiJoint2D> update) =>
        PhysicsGuards.UpdateNativeStruct(
            Entity.Inner,
            NativeMethods.acacia_joint2d_get,
            NativeMethods.acacia_joint2d_set,
            "Failed to read Joint2D",
            "Failed to write Joint2D",
            update
        );

    private protected FfiJoint2D ReadJoint() =>
        PhysicsGuards.ReadNativeStruct<FfiJoint2D>(
            Entity.Inner,
            NativeMethods.acacia_joint2d_get,
            "Failed to read Joint2D"
        );

    private protected void WriteJoint(FfiJoint2D data) =>
        PhysicsGuards.WriteNativeStruct(
            Entity.Inner,
            in data,
            NativeMethods.acacia_joint2d_set,
            "Failed to write Joint2D"
        );
}
