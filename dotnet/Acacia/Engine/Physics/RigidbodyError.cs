namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Why the engine refused a call on a rigidbody.</summary>
public enum RigidbodyError : byte
{
    /// <summary>The gravity scale is NaN, infinite or negative.</summary>
    InvalidGravityScale = 0,

    /// <summary>The linear damping is NaN, infinite or negative.</summary>
    InvalidLinearDamping = 1,

    /// <summary>The angular damping is NaN, infinite or negative.</summary>
    InvalidAngularDamping = 2,

    /// <summary>The mass override is NaN, infinite or not positive.</summary>
    InvalidMassOverride = 3,

    /// <summary>The node is dead or has no rigidbody.</summary>
    MissingRigidbody = 4,

    /// <summary>The app has no physics world.</summary>
    MissingPhysicsWorld = 5,

    /// <summary>A value has a component that is NaN or infinite.</summary>
    NotFinite = 6,

    /// <summary>A rotation is the zero quaternion, which turns nothing.</summary>
    ZeroRotation = 7,
}
#endif
