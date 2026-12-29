#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering2D;

/// <summary>How a <see cref="SpriteRenderer"/> picks the sprite pivot for rendering.</summary>
public abstract record PivotMode
{
    private PivotMode() { }

    /// <summary>Use the pivot baked into the <see cref="SpriteAsset"/>.</summary>
    public sealed record Asset : PivotMode;

    /// <summary>
    /// Override the asset's pivot with a normalized value over the sprite's rect,
    /// where <c>(0.5, 0.5)</c> is centered.
    /// </summary>
    public sealed record Override(Vector2 Pivot) : PivotMode;
}
