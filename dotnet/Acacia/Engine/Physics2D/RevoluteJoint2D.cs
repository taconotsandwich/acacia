namespace Acacia.Engine.Physics2D;

/// <summary>
/// A 2D revolute (hinge) joint. Pins two bodies at their anchor points and allows free rotation
/// around the implicit Z axis. Optionally clamps the relative angle to <see cref="MinAngle"/>
/// and <see cref="MaxAngle"/>.
/// </summary>
public sealed class RevoluteJoint2D : Joint2D
{
    internal RevoluteJoint2D(EntityRef entity)
        : base(entity) { }

    /// <summary>The minimum angle limit in radians. Setting also enables limits.</summary>
    public float MinAngle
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

    /// <summary>The maximum angle limit in radians. Setting also enables limits.</summary>
    public float MaxAngle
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
