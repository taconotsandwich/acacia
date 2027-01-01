#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a transient buffer created via <see cref="RenderGraph.CreateBuffer"/>.</summary>
public sealed class GraphBufferDesc
{
    public GraphBufferDesc(string name, long size)
    {
        ArgumentNullException.ThrowIfNull(name);
        Name = name;
        Size = size;
    }

    public string Name { get; }

    /// <summary>The size in bytes, which is positive.</summary>
    public long Size { get; }
}
