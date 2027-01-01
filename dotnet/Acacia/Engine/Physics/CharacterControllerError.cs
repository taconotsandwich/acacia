namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Why the engine refused a call on a character controller.</summary>
public enum CharacterControllerError : byte
{
    /// <summary>A motion has a component that is NaN or infinite.</summary>
    NotFinite = 0,

    /// <summary>The node is dead.</summary>
    DeadNode = 1,

    /// <summary>The app has no buffer for character motions.</summary>
    MissingMotionBuffer = 2,

    /// <summary>The node has no character controller.</summary>
    MissingController = 3,

    /// <summary>A dimension of the shape is out of its range.</summary>
    InvalidShape = 4,

    /// <summary>The skin width is NaN, infinite or not positive.</summary>
    InvalidSkinWidth = 5,

    /// <summary>The slope limit is NaN, infinite or negative.</summary>
    InvalidSlopeLimit = 6,

    /// <summary>The step height is NaN, infinite or negative.</summary>
    InvalidStepHeight = 7,

    /// <summary>The snap distance is NaN, infinite or negative.</summary>
    InvalidSnapToGround = 8,

    /// <summary>The iteration count is zero.</summary>
    InvalidMaxIterations = 9,
}
#endif
