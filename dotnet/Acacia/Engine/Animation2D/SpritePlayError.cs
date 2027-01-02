namespace Acacia.Engine.Animation2D;

/// <summary>Why a <see cref="SpriteAnimator"/> refused a call.</summary>
public enum SpritePlayError : byte
{
    /// <summary>The node is dead or carries no <see cref="SpriteAnimator"/>.</summary>
    MissingAnimator = 0,

    /// <summary>The clip reference is empty.</summary>
    EmptyClip = 1,

    /// <summary>The clip is not in the asset catalog, or the catalog files it under another type.</summary>
    UnresolvedClip = 2,

    /// <summary>The playback speed is not finite.</summary>
    InvalidSpeed = 3,

    /// <summary>The playhead time is not finite.</summary>
    InvalidTime = 4,
}
