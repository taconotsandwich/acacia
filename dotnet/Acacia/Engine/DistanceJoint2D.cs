namespace Acacia.Engine;

/// <summary>
/// A 2D distance (rope) joint. Enforces an upper bound on the world-space distance between
/// two bodies' anchor points while allowing slack — bodies may move freely within
/// <see cref="MaxDistance"/> but cannot exceed it.
/// </summary>
public sealed class DistanceJoint2D : Joint2D
{
    internal DistanceJoint2D(EntityRef entity) : base(entity) { }

    /// <summary>Maximum allowed distance between the two anchor points.</summary>
    public float MaxDistance
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.MaxLimit; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.MaxLimit = value; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }
}
