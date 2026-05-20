namespace Acacia.Engine;

/// <summary>A 2D spring joint applying a spring force between two anchors at a rest distance.</summary>
public sealed class SpringJoint2D : Joint2D
{
    internal SpringJoint2D(EntityRef entity) : base(entity) { }

    /// <summary>The spring stiffness coefficient.</summary>
    public float Stiffness
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.Stiffness; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.Stiffness = value; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The spring damping coefficient.</summary>
    public float Damping
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.Damping; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.Damping = value; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The target rest distance of the spring.</summary>
    public float TargetDistance
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.MinLimit; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.MinLimit = value; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }
}
