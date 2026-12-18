namespace Acacia.Engine.Physics3D;

/// <summary>A fixed joint that locks two bodies together with no relative movement.</summary>
public sealed class FixedJoint3D : Joint3D
{
    internal FixedJoint3D(EntityRef entity)
        : base(entity) { }
}
