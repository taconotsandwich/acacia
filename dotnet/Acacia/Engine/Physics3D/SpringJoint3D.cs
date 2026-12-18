namespace Acacia.Engine.Physics3D;

/// <summary>A spring joint that applies a spring force to maintain a rest distance.</summary>
public sealed class SpringJoint3D : Joint3D
{
    internal SpringJoint3D(EntityRef entity)
        : base(entity) { }

    /// <summary>The spring stiffness coefficient.</summary>
    public float Stiffness
    {
        get => ReadJoint().Stiffness;
        set => UpdateJoint((ref FfiJoint data) => data.Stiffness = value);
    }

    /// <summary>The spring damping coefficient.</summary>
    public float Damping
    {
        get => ReadJoint().Damping;
        set => UpdateJoint((ref FfiJoint data) => data.Damping = value);
    }

    /// <summary>The target rest distance of the spring.</summary>
    public float TargetDistance
    {
        get => ReadJoint().MinLimit;
        set => UpdateJoint((ref FfiJoint data) => data.MinLimit = value);
    }
}
