namespace Acacia.Engine.Rendering2D;

/// <summary>Per-renderer sampler filter override for a <see cref="SpriteRenderer"/>.</summary>
public enum SpriteFilterMode : byte
{
    /// <summary>Inherit the sampler filter mode baked into the sprite's texture atlas.</summary>
    Atlas = 0,

    /// <summary>Force point (nearest-neighbour) sampling regardless of atlas setting.</summary>
    Nearest = 1,

    /// <summary>Force bilinear sampling regardless of atlas setting.</summary>
    Linear = 2,
}
