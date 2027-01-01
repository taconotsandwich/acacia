namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Why the engine refused a call on the physics world.</summary>
public enum PhysicsError : byte
{
    /// <summary>The app has no such physics world.</summary>
    MissingPhysicsWorld = 0,

    /// <summary>A value has a component that is NaN or infinite.</summary>
    NotFinite = 1,
}
#endif
