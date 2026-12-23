namespace Acacia.Engine.Rendering;

/// <summary>
/// The render layers a camera sees, or the layers a renderer, decal or gizmo
/// is on. The project's render layer settings name the layers.
/// </summary>
public readonly record struct RenderLayerMask(uint Value)
{
    public static RenderLayerMask None => new(0);
    public static RenderLayerMask All => new(uint.MaxValue);
    public static RenderLayerMask Default => new(1);

    public static int NameToLayer(string name) => LayerNameLookup.NameToLayer(0, name);

    public static string? LayerToName(int layer) => LayerNameLookup.LayerToName(0, layer);

    public static RenderLayerMask GetMask(int layer) => new(LayerNameLookup.GetMask(layer));

    public static RenderLayerMask NamesToMask(params string[] names) => new(LayerNameLookup.GetMask(0, names));

    public static implicit operator uint(RenderLayerMask mask) => mask.Value;

    public static implicit operator RenderLayerMask(uint mask) => new(mask);
}
