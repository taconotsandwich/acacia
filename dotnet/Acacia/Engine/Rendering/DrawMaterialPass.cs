#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a declared pass drawing materials tagged with a <see cref="MaterialPassTag"/>.</summary>
public sealed class DrawMaterialPass
{
    public DrawMaterialPass(MaterialPassTag tag, AcaciaRenderTarget destination)
    {
        Tag = tag;
        Destination = destination;
    }

    public string Name { get; init; } = string.Empty;
    public MaterialPassTag Tag { get; }
    public AcaciaRenderTarget Destination { get; }
    public AcaciaRenderTarget? Depth { get; init; }
    public uint? CullingMask { get; init; }
}
