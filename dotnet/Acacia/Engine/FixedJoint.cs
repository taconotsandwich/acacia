namespace Acacia.Engine;

/// <summary>A fixed joint that locks two bodies together with no relative movement.</summary>
public sealed class FixedJoint : Joint
{
    internal FixedJoint(EntityRef entity) : base(entity) { }
}
