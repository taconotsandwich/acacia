namespace Acacia.Engine.Physics2D;

/// <summary>A 2D fixed joint that locks two bodies together with no relative movement.</summary>
public sealed class FixedJoint2D : Joint2D
{
    internal FixedJoint2D(EntityRef entity)
        : base(entity) { }
}
