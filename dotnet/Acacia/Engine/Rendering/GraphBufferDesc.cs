#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a transient buffer created via <see cref="RenderGraph.CreateBuffer"/>.</summary>
public sealed class GraphBufferDesc
{
    public GraphBufferDesc(string name, ulong size)
    {
        ArgumentNullException.ThrowIfNull(name);
        Name = name;
        Size = size;
    }

    public string Name { get; }

    public ulong Size { get; }

    public GraphBufferUsage Usage { get; init; } = GraphBufferUsage.Storage;
}
