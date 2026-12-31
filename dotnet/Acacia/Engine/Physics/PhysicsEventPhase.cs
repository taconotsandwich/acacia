namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>The phase of a physics contact or trigger event.</summary>
public enum PhysicsEventPhase : byte
{
    /// <summary>The collision or trigger overlap began in this physics step.</summary>
    Enter = 0,

    /// <summary>
    /// The collision or trigger overlap continues from an earlier physics step. Sent on every step that leaves at
    /// least one body of the pair awake: a pair whose bodies are all asleep or static sends no <see cref="Stay"/>,
    /// and sends it again, with no second <see cref="Enter"/>, once one of them wakes.
    /// </summary>
    Stay = 1,

    /// <summary>
    /// The collision or trigger overlap ended in this physics step. Sent also when the pair ends while its bodies
    /// are asleep, as when a body is removed or a collider is disabled.
    /// </summary>
    Exit = 2,
}
#endif
