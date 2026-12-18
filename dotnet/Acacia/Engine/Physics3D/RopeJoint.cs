namespace Acacia.Engine.Physics3D;

/// <summary>A rope joint that constrains the maximum distance between two bodies.</summary>
public sealed class RopeJoint : Joint3D
{
    internal RopeJoint(EntityRef entity)
        : base(entity) { }

    /// <summary>The maximum distance between the two anchor points.</summary>
    public float MaxDistance
    {
        get => ReadJoint().MaxLimit;
        set => UpdateJoint((ref FfiJoint data) => data.MaxLimit = value);
    }
}
