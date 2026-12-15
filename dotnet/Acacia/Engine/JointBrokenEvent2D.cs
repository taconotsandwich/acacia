namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
/// <summary>Describes a 2D joint that exceeded its break force or torque threshold.</summary>
public readonly struct JointBrokenEvent2D
{
    public Node? Joint { get; }

    public Node? BodyA { get; }

    public Node? BodyB { get; }

    public float BreakingForce { get; }

    public float BreakingTorque { get; }

    public JointBrokenEvent2D(
        Node? joint,
        Node? bodyA,
        Node? bodyB,
        float breakingForce,
        float breakingTorque)
    {
        Joint = joint;
        BodyA = bodyA;
        BodyB = bodyB;
        BreakingForce = breakingForce;
        BreakingTorque = breakingTorque;
    }
}
#endif
