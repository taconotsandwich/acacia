namespace Acacia.Engine.Rendering2D;

/// <summary>Validation failure kind reported when configuring a <see cref="ParallaxLayer"/>.</summary>
public enum ParallaxLayerError : byte
{
    /// <summary><see cref="ParallaxLayer.ScrollFactor"/> contains a non-finite component.</summary>
    ScrollFactorOutOfRange = 0,

    /// <summary><see cref="ParallaxLayer.RepeatSize"/> contains a non-finite or negative component.</summary>
    RepeatSizeOutOfRange = 1,

    /// <summary><see cref="ParallaxLayer.Autoscroll"/> contains a non-finite component.</summary>
    AutoscrollOutOfRange = 2,

    /// <summary>
    /// <see cref="ParallaxLayer.Clock"/> is empty, exceeds 64 UTF-8 bytes, or contains invalid characters.
    /// </summary>
    InvalidClock = 3,
}
