using System.Numerics;

namespace Acacia.Engine.Physics3D;

/// <summary>A prismatic (slider) joint that allows translation along a single axis.</summary>
public sealed class PrismaticJoint3D : Joint3D
{
    internal PrismaticJoint3D(EntityRef entity)
        : base(entity) { }

    /// <summary>The axis of translation in local space.</summary>
    public Vector3 Axis
    {
        get
        {
            FfiJoint data = ReadJoint();
            return new Vector3(data.AxisX, data.AxisY, data.AxisZ);
        }
        set =>
            UpdateJoint(
                (ref FfiJoint data) =>
                {
                    data.AxisX = value.X;
                    data.AxisY = value.Y;
                    data.AxisZ = value.Z;
                }
            );
    }

    /// <summary>The minimum translation limit.</summary>
    public float MinTranslation
    {
        get => ReadJoint().MinLimit;
        set =>
            UpdateJoint(
                (ref FfiJoint data) =>
                {
                    data.MinLimit = value;
                    data.HasLimits = 1;
                }
            );
    }

    /// <summary>The maximum translation limit.</summary>
    public float MaxTranslation
    {
        get => ReadJoint().MaxLimit;
        set =>
            UpdateJoint(
                (ref FfiJoint data) =>
                {
                    data.MaxLimit = value;
                    data.HasLimits = 1;
                }
            );
    }
}
