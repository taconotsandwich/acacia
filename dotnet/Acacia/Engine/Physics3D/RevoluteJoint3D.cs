using System.Numerics;

namespace Acacia.Engine.Physics3D;

/// <summary>A revolute (hinge) joint that allows rotation around a single axis.</summary>
public sealed class RevoluteJoint3D : Joint3D
{
    internal RevoluteJoint3D(EntityRef entity)
        : base(entity) { }

    /// <summary>The axis of rotation in local space.</summary>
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

    /// <summary>The minimum angle limit in radians.</summary>
    public float MinAngle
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

    /// <summary>The maximum angle limit in radians.</summary>
    public float MaxAngle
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
