namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Why the engine refused a call on a collider.</summary>
public enum ColliderError : byte
{
    /// <summary>A dimension or point of the shape is out of its range.</summary>
    InvalidShape = 0,

    /// <summary>The friction is outside 0 to 1.</summary>
    InvalidFriction = 1,

    /// <summary>The restitution is outside 0 to 1.</summary>
    InvalidRestitution = 2,

    /// <summary>The offset has a component that is NaN or infinite.</summary>
    InvalidOffset = 3,

    /// <summary>The density is NaN, infinite or not positive.</summary>
    InvalidDensity = 4,

    /// <summary>The contact skin is NaN, infinite or negative.</summary>
    InvalidContactSkin = 5,

    /// <summary>The node is dead or has no collider.</summary>
    MissingCollider = 6,
}
#endif
