namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Describes a 3D joint that exceeded its break force or torque threshold.</summary>
public readonly struct JointBrokenEvent3D
{
    public Node? Joint { get; }

    public Node? BodyA { get; }

    public Node? BodyB { get; }

    public float BreakingForce { get; }

    public float BreakingTorque { get; }

    public JointBrokenEvent3D(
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
