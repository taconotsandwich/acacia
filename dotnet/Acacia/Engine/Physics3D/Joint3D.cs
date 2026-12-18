using System.Numerics;

namespace Acacia.Engine.Physics3D;

/// <summary>Base class for all physics joints connecting two bodies.</summary>
public abstract partial class Joint3D : Component3D
{
    internal Joint3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The entity connected to this joint.</summary>
    public EntityRef ConnectedBody
    {
        get => new(new Entity { Bits = ReadJoint().ConnectedEntity });
        set
        {
            FfiJoint data = ReadJoint();
            data.ConnectedEntity = value.Inner.Bits;
            WriteJoint(data);
        }
    }

    /// <summary>The anchor point on the local body in local space.</summary>
    public Vector3 AnchorA
    {
        get
        {
            FfiJoint data = ReadJoint();
            var value = new Vector3(data.AnchorAX, data.AnchorAY, data.AnchorAZ);
            PhysicsGuards.RequireFinite(value, nameof(AnchorA));
            return value;
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            FfiJoint data = ReadJoint();
            data.AnchorAX = value.X;
            data.AnchorAY = value.Y;
            data.AnchorAZ = value.Z;
            WriteJoint(data);
        }
    }

    /// <summary>The anchor point on the connected body in local space.</summary>
    public Vector3 AnchorB
    {
        get
        {
            FfiJoint data = ReadJoint();
            var value = new Vector3(data.AnchorBX, data.AnchorBY, data.AnchorBZ);
            PhysicsGuards.RequireFinite(value, nameof(AnchorB));
            return value;
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            FfiJoint data = ReadJoint();
            data.AnchorBX = value.X;
            data.AnchorBY = value.Y;
            data.AnchorBZ = value.Z;
            WriteJoint(data);
        }
    }

    /// <summary>The force threshold at which this joint breaks. float.MaxValue means unbreakable.</summary>
    public float BreakForce
    {
        get => PhysicsGuards.RequireNonNegative(ReadJoint().BreakForce, nameof(BreakForce));
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiJoint data = ReadJoint();
            data.BreakForce = value;
            WriteJoint(data);
        }
    }

    /// <summary>The torque threshold at which this joint breaks. float.MaxValue means unbreakable.</summary>
    public float BreakTorque
    {
        get => PhysicsGuards.RequireNonNegative(ReadJoint().BreakTorque, nameof(BreakTorque));
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiJoint data = ReadJoint();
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
            FfiJoint data = ReadJoint();
            data.EnableCollision = value ? (byte)1 : (byte)0;
            WriteJoint(data);
        }
    }

    private protected void UpdateJoint(PhysicsGuards.NativeStructUpdate<FfiJoint> update) =>
        PhysicsGuards.UpdateNativeStruct(
            Entity.Inner,
            NativeMethods.acacia_joint3d_get,
            NativeMethods.acacia_joint3d_set,
            "Failed to read Joint3D",
            "Failed to write Joint3D",
            update
        );

    private protected FfiJoint ReadJoint() =>
        PhysicsGuards.ReadNativeStruct<FfiJoint>(
            Entity.Inner,
            NativeMethods.acacia_joint3d_get,
            "Failed to read Joint3D"
        );

    private protected void WriteJoint(FfiJoint data) =>
        PhysicsGuards.WriteNativeStruct(
            Entity.Inner,
            in data,
            NativeMethods.acacia_joint3d_set,
            "Failed to write Joint3D"
        );
}
