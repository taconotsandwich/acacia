namespace Acacia.Engine.Zones;

/// <summary>
/// The zone layers a zone is on. Zone layers are named in the project's zone
/// layer settings, separately from render and physics layers.
/// </summary>
public readonly record struct ZoneLayerMask(uint Value)
{
    public static ZoneLayerMask None => new(0);
    public static ZoneLayerMask All => new(uint.MaxValue);
    public static ZoneLayerMask Default => new(1);

    public static int NameToLayer(string name) => LayerNameLookup.NameToLayer(2, name);

    public static string? LayerToName(int layer) => LayerNameLookup.LayerToName(2, layer);

    public static ZoneLayerMask GetMask(int layer) => new(LayerNameLookup.GetMask(layer));

    public static ZoneLayerMask NamesToMask(params string[] names) => new(LayerNameLookup.GetMask(2, names));

    public static implicit operator uint(ZoneLayerMask mask) => mask.Value;

    public static implicit operator ZoneLayerMask(uint mask) => new(mask);
}
