namespace Acacia.Engine.Rendering;

public readonly record struct RenderLayerMask(uint Value)
{
    public static RenderLayerMask None => new(0);
    public static RenderLayerMask All => new(uint.MaxValue);
    public static RenderLayerMask Default => new(1);

    public static int NameToLayer(string name) => LayerNameLookup.NameToLayer(0, name);

    public static string? LayerToName(int layer) => LayerNameLookup.LayerToName(0, layer);

    public static uint GetMask(int layer) => LayerNameLookup.GetMask(layer);

    public static uint GetMask(params string[] names) => LayerNameLookup.GetMask(0, names);

    public static implicit operator uint(RenderLayerMask mask) => mask.Value;

    public static implicit operator RenderLayerMask(uint mask) => new(mask);
}
