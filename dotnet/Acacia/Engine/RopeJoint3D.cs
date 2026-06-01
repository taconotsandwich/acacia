namespace Acacia.Engine;

/// <summary>A rope joint that constrains the maximum distance between two bodies.</summary>
public sealed class RopeJoint3D : Joint3D
{
    internal RopeJoint3D(EntityRef entity) : base(entity) { }

    /// <summary>The maximum distance between the two anchor points.</summary>
    public float MaxDistance
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.MaxLimit; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.MaxLimit = value; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }
}
