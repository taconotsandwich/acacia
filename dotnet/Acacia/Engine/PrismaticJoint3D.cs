using System.Numerics;

namespace Acacia.Engine;

/// <summary>A prismatic (slider) joint that allows translation along a single axis.</summary>
public sealed class PrismaticJoint3D : Joint3D
{
    internal PrismaticJoint3D(EntityRef entity) : base(entity) { }

    /// <summary>The axis of translation in local space.</summary>
    public Vector3 Axis
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return new Vector3(data.AxisX, data.AxisY, data.AxisZ); } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.AxisX = value.X; data.AxisY = value.Y; data.AxisZ = value.Z; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The minimum translation limit.</summary>
    public float MinTranslation
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.MinLimit; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.MinLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>The maximum translation limit.</summary>
    public float MaxTranslation
    {
        get { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); return data.MaxLimit; } }
        set { unsafe { FfiJoint data; NativeMethods.acacia_joint_get(Entity.Inner, (nint)(&data)); data.MaxLimit = value; data.HasLimits = 1; NativeMethods.acacia_joint_set(Entity.Inner, (nint)(&data)); } }
    }
}
