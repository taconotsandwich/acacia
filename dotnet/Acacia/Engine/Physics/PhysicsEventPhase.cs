namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>The phase of a physics contact or trigger event.</summary>
public enum PhysicsEventPhase : byte
{
    /// <summary>The collision/trigger just started this frame.</summary>
    Enter = 0,

    /// <summary>The collision/trigger is ongoing from a previous frame.</summary>
    Stay = 1,

    /// <summary>The collision/trigger ended this frame.</summary>
    Exit = 2,
}
#endif
