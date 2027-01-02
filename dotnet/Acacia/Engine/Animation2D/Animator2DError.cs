namespace Acacia.Engine.Animation2D;

/// <summary>Why an <see cref="Animator2D"/> refused a call.</summary>
public enum Animator2DError : byte
{
    /// <summary>The node is dead or carries no <see cref="Animator2D"/>.</summary>
    MissingAnimator = 0,

    /// <summary>The asset reference is empty.</summary>
    EmptyAsset = 1,

    /// <summary>The asset is not in the asset catalog, or the catalog files it under another type.</summary>
    UnresolvedAsset = 2,

    /// <summary>The animator has no track at the index.</summary>
    TrackOutOfBounds = 3,

    /// <summary>The track plays nothing.</summary>
    TrackNotActive = 4,

    /// <summary>The playback to follow is not active or queued on any track.</summary>
    PredecessorNotFound = 5,

    /// <summary>The track's queue of follow-ons is full.</summary>
    QueueFull = 6,

    /// <summary>The table of mix durations is full.</summary>
    MixTableFull = 7,

    /// <summary>The skeleton has no bone, slot or constraint at the index.</summary>
    IndexOutOfRange = 8,

    /// <summary>The fade is not valid.</summary>
    InvalidFade = 9,

    /// <summary>The speed is negative or not finite.</summary>
    InvalidSpeed = 10,

    /// <summary>The alpha or mix weight is outside 0 to 1, or not finite.</summary>
    InvalidAlpha = 11,

    /// <summary>A delay, seek time, vector, softness or bend is not valid.</summary>
    InvalidParameter = 12,

    /// <summary>The runtime skin was made in another world, or its world is gone.</summary>
    InvalidRuntimeSkin = 13,
}
