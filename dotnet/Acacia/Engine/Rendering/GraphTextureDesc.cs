#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a transient texture created via <see cref="RenderGraph.CreateTexture"/>.</summary>
public sealed class GraphTextureDesc
{
    public GraphTextureDesc(string name, TextureFormat format)
    {
        ArgumentNullException.ThrowIfNull(name);
        EnumGuards.ThrowIfUndefined(format, nameof(format));
        Name = name;
        Format = format;
    }

    public string Name { get; }

    public TextureFormat Format { get; }

    public GraphTextureSize Size { get; init; } = new GraphTextureSize.ViewportRelative(1.0f);

    public int MipLevels { get; init; } = 1;

    public int SampleCount { get; init; } = 1;

    /// <summary>
    /// What a pass that writes the texture without loading it clears it to. The texture holds these numbers
    /// after the clear: they are linear and may exceed 1. <see cref="Mathematics.Color.ToLinear"/> gives those
    /// of a color.
    /// </summary>
    public Vector4? ClearColor { get; init; }
}
