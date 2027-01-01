namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>
/// A motor that drives a revolute or prismatic joint along its free axis: toward
/// <see cref="TargetVelocity"/> and <see cref="TargetPosition"/>, with the given spring
/// <see cref="Stiffness"/> and <see cref="Damping"/>, pushing with at most <see cref="MaxForce"/>.
/// An unset motor has no force limit.
/// </summary>
public readonly record struct JointMotor(
    float TargetVelocity,
    float TargetPosition,
    float Stiffness,
    float Damping,
    float MaxForce = float.MaxValue
)
{
    private readonly float? _maxForce = MaxForce;

    /// <summary>The largest force the motor pushes with.</summary>
    public float MaxForce
    {
        get => _maxForce ?? float.MaxValue;
        init => _maxForce = value;
    }

    public bool Equals(JointMotor other) =>
        TargetVelocity.Equals(other.TargetVelocity)
        && TargetPosition.Equals(other.TargetPosition)
        && Stiffness.Equals(other.Stiffness)
        && Damping.Equals(other.Damping)
        && MaxForce.Equals(other.MaxForce);

    public override int GetHashCode() => HashCode.Combine(TargetVelocity, TargetPosition, Stiffness, Damping, MaxForce);
}
#endif
