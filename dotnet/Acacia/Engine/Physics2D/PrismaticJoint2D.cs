using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// A 2D prismatic (slider) joint. Bodies translate along the configured local <see cref="Axis"/>
/// and relative rotation is locked. Optionally clamps the translation to
/// <see cref="MinDistance"/> and <see cref="MaxDistance"/>.
/// </summary>
public sealed class PrismaticJoint2D : Joint2D
{
    internal PrismaticJoint2D(EntityRef entity)
        : base(entity) { }

    /// <summary>The translation axis in local space.</summary>
    public Vector2 Axis
    {
        get
        {
            FfiJoint2D data = ReadJoint();
            return new Vector2(data.AxisX, data.AxisY);
        }
        set =>
            UpdateJoint(
                (ref FfiJoint2D data) =>
                {
                    data.AxisX = value.X;
                    data.AxisY = value.Y;
                }
            );
    }

    /// <summary>The minimum translation along the axis. Setting also enables limits.</summary>
    public float MinDistance
    {
        get => ReadJoint().MinLimit;
        set =>
            UpdateJoint(
                (ref FfiJoint2D data) =>
                {
                    data.MinLimit = value;
                    data.HasLimits = 1;
                }
            );
    }

    /// <summary>The maximum translation along the axis. Setting also enables limits.</summary>
    public float MaxDistance
    {
        get => ReadJoint().MaxLimit;
        set =>
            UpdateJoint(
                (ref FfiJoint2D data) =>
                {
                    data.MaxLimit = value;
                    data.HasLimits = 1;
                }
            );
    }
}
