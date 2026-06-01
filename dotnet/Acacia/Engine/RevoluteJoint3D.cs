using System.Numerics;

namespace Acacia.Engine;

/// <summary>A revolute (hinge) joint that allows rotation around a single axis.</summary>
public sealed class RevoluteJoint3D : Joint3D
{
    internal RevoluteJoint3D(EntityRef entity) : base(entity) { }

    /// <summary>The axis of rotation in local space.</summary>
    public Vector3 Axis
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return new Vector3(data.AxisX, data.AxisY, data.AxisZ); } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.AxisX = value.X; data.AxisY = value.Y; data.AxisZ = value.Z; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The minimum angle limit in radians.</summary>
    public float MinAngle
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.MinLimit; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.MinLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The maximum angle limit in radians.</summary>
    public float MaxAngle
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.MaxLimit; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.MaxLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }
}
