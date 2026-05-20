using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// A 2D prismatic (slider) joint. Bodies translate along the configured local <see cref="Axis"/>
/// and relative rotation is locked. Optionally clamps the translation to
/// <see cref="MinDistance"/> and <see cref="MaxDistance"/>.
/// </summary>
public sealed class PrismaticJoint2D : Joint2D
{
    internal PrismaticJoint2D(EntityRef entity) : base(entity) { }

    /// <summary>The translation axis in local space.</summary>
    public Vector2 Axis
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return new Vector2(data.AxisX, data.AxisY); } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.AxisX = value.X; data.AxisY = value.Y; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The minimum translation along the axis. Setting also enables limits.</summary>
    public float MinDistance
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.MinLimit; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.MinLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The maximum translation along the axis. Setting also enables limits.</summary>
    public float MaxDistance
    {
        get { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); return data.MaxLimit; } }
        set { unsafe { FfiJoint2D data; NativeMethods.acacia_joint_2d_get(Entity.Inner, (nint)(&data)); data.MaxLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_2d_set(Entity.Inner, (nint)(&data)); } }
    }
}
