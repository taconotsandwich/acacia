namespace Acacia.Engine;

/// <summary>A spring joint that applies a spring force to maintain a rest distance.</summary>
public sealed class SpringJoint3D : Joint3D
{
    internal SpringJoint3D(EntityRef entity) : base(entity) { }

    /// <summary>The spring stiffness coefficient.</summary>
    public float Stiffness
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.Stiffness; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.Stiffness = value; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The spring damping coefficient.</summary>
    public float Damping
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.Damping; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.Damping = value; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The target rest distance of the spring.</summary>
    public float TargetDistance
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.MinLimit; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.MinLimit = value; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }
}
