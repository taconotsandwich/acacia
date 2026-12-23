namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>
/// A motor that drives a revolute or prismatic joint along its free axis: toward
/// <see cref="TargetVelocity"/> and <see cref="TargetPosition"/>, with the given spring
/// <see cref="Stiffness"/> and <see cref="Damping"/>, pushing with at most <see cref="MaxForce"/>.
/// </summary>
public readonly record struct JointMotor(
    float TargetVelocity,
    float TargetPosition,
    float Stiffness,
    float Damping,
    float MaxForce = float.MaxValue
);
#endif
