#nullable enable
using Acacia.Engine.Mathematics;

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

    public uint MipLevels { get; init; } = 1;

    public uint SampleCount { get; init; } = 1;

    public Color? ClearColor { get; init; }
}
