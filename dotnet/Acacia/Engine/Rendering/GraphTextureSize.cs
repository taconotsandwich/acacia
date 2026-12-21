#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Sizing policy for a transient <see cref="RenderGraph"/> texture.</summary>
public abstract record GraphTextureSize
{
    private GraphTextureSize() { }

    /// <summary>Fraction of the camera render viewport (1.0 = full viewport, 0.5 = half).</summary>
    public sealed record ViewportRelative(float Scale = 1.0f) : GraphTextureSize;

    /// <summary>Fraction of the native output viewport, independent of render scale.</summary>
    public sealed record OutputRelative(float Scale = 1.0f) : GraphTextureSize;

    /// <summary>Match another texture's dimensions scaled by <see cref="Scale"/>.</summary>
    public sealed record Matching(RenderTextureHandle Reference, float Scale = 1.0f) : GraphTextureSize;

    /// <summary>Absolute pixel dimensions.</summary>
    public sealed record Fixed(uint Width, uint Height) : GraphTextureSize;
}
