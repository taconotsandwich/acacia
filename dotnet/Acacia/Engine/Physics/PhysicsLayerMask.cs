namespace Acacia.Engine.Physics;

public readonly record struct PhysicsLayerMask(uint Value)
{
    public static PhysicsLayerMask None => new(0);
    public static PhysicsLayerMask All => new(uint.MaxValue);
    public static PhysicsLayerMask Default => new(1);

    public static int NameToLayer(string name) => LayerNameLookup.NameToLayer(1, name);

    public static string? LayerToName(int layer) => LayerNameLookup.LayerToName(1, layer);

    public static uint GetMask(int layer) => LayerNameLookup.GetMask(layer);

    public static uint GetMask(params string[] names) => LayerNameLookup.GetMask(1, names);

    public static implicit operator uint(PhysicsLayerMask mask) => mask.Value;

    public static implicit operator PhysicsLayerMask(uint mask) => new(mask);
}
