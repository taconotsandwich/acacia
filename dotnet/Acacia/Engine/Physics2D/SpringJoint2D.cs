namespace Acacia.Engine.Physics2D;

/// <summary>A 2D spring joint applying a spring force between two anchors at a rest distance.</summary>
public sealed class SpringJoint2D : Joint2D
{
    internal SpringJoint2D(EntityRef entity)
        : base(entity) { }

    /// <summary>The spring stiffness coefficient.</summary>
    public float Stiffness
    {
        get => ReadJoint().Stiffness;
        set => UpdateJoint((ref FfiJoint2D data) => data.Stiffness = value);
    }

    /// <summary>The spring damping coefficient.</summary>
    public float Damping
    {
        get => ReadJoint().Damping;
        set => UpdateJoint((ref FfiJoint2D data) => data.Damping = value);
    }

    /// <summary>The target rest distance of the spring.</summary>
    public float TargetDistance
    {
        get => ReadJoint().MinLimit;
        set => UpdateJoint((ref FfiJoint2D data) => data.MinLimit = value);
    }
}
