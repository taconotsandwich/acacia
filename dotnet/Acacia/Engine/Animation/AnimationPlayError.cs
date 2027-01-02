namespace Acacia.Engine.Animation;

/// <summary>Why an animator did not play a state or a montage.</summary>
public enum AnimationPlayError : byte
{
    /// <summary>The fade's seconds are negative or not finite.</summary>
    InvalidFade = 0,

    /// <summary>The speed is not finite.</summary>
    InvalidSpeed = 1,

    /// <summary>The montage asset is not loaded.</summary>
    MontageNotLoaded = 2,
}
