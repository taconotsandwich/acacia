namespace Acacia.Engine.Physics2D;

/// <summary>
/// A 2D distance (rope) joint. Enforces an upper bound on the world-space distance between
/// two bodies' anchor points while allowing slack — bodies may move freely within
/// <see cref="MaxDistance"/> but cannot exceed it.
/// </summary>
public sealed class DistanceJoint : Joint2D
{
    internal DistanceJoint(EntityRef entity)
        : base(entity) { }

    /// <summary>Maximum allowed distance between the two anchor points.</summary>
    public float MaxDistance
    {
        get => ReadJoint().MaxLimit;
        set => UpdateJoint((ref FfiJoint2D data) => data.MaxLimit = value);
    }
}
