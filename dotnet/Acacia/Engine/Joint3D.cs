using System.Numerics;

namespace Acacia.Engine;

/// <summary>Base class for all physics joints connecting two bodies.</summary>
public abstract class Joint3D : Component3D
{
    internal Joint3D(EntityRef entity) { Entity = entity; Transform3D = Transform3D.For(entity.Inner); }

    /// <summary>The entity connected to this joint.</summary>
    public EntityRef ConnectedBody
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return new EntityRef(new Entity { Bits = data.ConnectedEntity }); } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.ConnectedEntity = value.Inner.Bits; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The anchor point on the local body in local space.</summary>
    public Vector3 AnchorA
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return new Vector3(data.AnchorAX, data.AnchorAY, data.AnchorAZ); } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.AnchorAX = value.X; data.AnchorAY = value.Y; data.AnchorAZ = value.Z; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The anchor point on the connected body in local space.</summary>
    public Vector3 AnchorB
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return new Vector3(data.AnchorBX, data.AnchorBY, data.AnchorBZ); } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.AnchorBX = value.X; data.AnchorBY = value.Y; data.AnchorBZ = value.Z; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The force threshold at which this joint breaks. float.MaxValue means unbreakable.</summary>
    public float BreakForce
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.BreakForce; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.BreakForce = value; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The torque threshold at which this joint breaks. float.MaxValue means unbreakable.</summary>
    public float BreakTorque
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.BreakTorque; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.BreakTorque = value; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Whether connected bodies should collide with each other.</summary>
    public bool CollideConnected
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.EnableCollision != 0; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.EnableCollision = value ? (byte)1 : (byte)0; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }
}
