namespace Acacia.Engine.Physics3D;

/// <summary>A spherical (ball-and-socket) joint that allows rotation in all directions.</summary>
public sealed class SphericalJoint : Joint3D
{
    internal SphericalJoint(EntityRef entity)
        : base(entity) { }

    /// <summary>The maximum cone angle in radians. Set to limit the swing range.</summary>
    public float MaxConeAngle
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
