using System.Numerics;

namespace Acacia.Engine;

/// <summary>Base class for all 2D physics joints connecting two bodies. Mirrors <see cref="Joint3D"/>.</summary>
public abstract class Joint2D : Component2D
{
    internal Joint2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>The entity connected to this joint.</summary>
    public EntityRef ConnectedBody
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return new EntityRef(new Entity { Bits = data.ConnectedEntity }); } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.ConnectedEntity = value.Inner.Bits; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The anchor point on the local body in local space.</summary>
    public Vector2 AnchorA
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return new Vector2(data.AnchorAX, data.AnchorAY); } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.AnchorAX = value.X; data.AnchorAY = value.Y; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The anchor point on the connected body in local space.</summary>
    public Vector2 AnchorB
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return new Vector2(data.AnchorBX, data.AnchorBY); } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.AnchorBX = value.X; data.AnchorBY = value.Y; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The force threshold at which this joint breaks. <c>float.MaxValue</c> means unbreakable.</summary>
    public float BreakForce
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.BreakForce; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.BreakForce = value; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The torque threshold at which this joint breaks. <c>float.MaxValue</c> means unbreakable.</summary>
    public float BreakTorque
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.BreakTorque; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.BreakTorque = value; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Whether connected bodies should collide with each other.</summary>
    public bool CollideConnected
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.EnableCollision != 0; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.EnableCollision = value ? (byte)1 : (byte)0; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }
}
