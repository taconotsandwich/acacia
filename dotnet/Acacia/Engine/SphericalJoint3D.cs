namespace Acacia.Engine;

/// <summary>A spherical (ball-and-socket) joint that allows rotation in all directions.</summary>
public sealed class SphericalJoint3D : Joint3D
{
    internal SphericalJoint3D(EntityRef entity) : base(entity) { }

    /// <summary>The maximum cone angle in radians. Set to limit the swing range.</summary>
    public float MaxConeAngle
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.MaxLimit; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.MaxLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }
}
