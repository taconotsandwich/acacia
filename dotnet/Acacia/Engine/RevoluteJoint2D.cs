namespace Acacia.Engine;

/// <summary>
/// A 2D revolute (hinge) joint. Pins two bodies at their anchor points and allows free rotation
/// around the implicit Z axis. Optionally clamps the relative angle to <see cref="MinAngle"/>
/// and <see cref="MaxAngle"/>.
/// </summary>
public sealed class RevoluteJoint2D : Joint2D
{
    internal RevoluteJoint2D(EntityRef entity) : base(entity) { }

    /// <summary>The minimum angle limit in radians. Setting also enables limits.</summary>
    public float MinAngle
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.MinLimit; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.MinLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The maximum angle limit in radians. Setting also enables limits.</summary>
    public float MaxAngle
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.MaxLimit; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.MaxLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }
}
