namespace Acacia.Engine.Physics;

public readonly record struct PhysicsLayerMask(uint Value)
{
    public static PhysicsLayerMask None => new(0);
    public static PhysicsLayerMask All => new(uint.MaxValue);
    public static PhysicsLayerMask Default => new(1);

    public static int NameToLayer(string name) => LayerNameLookup.NameToLayer(1, name);

    public static string? LayerToName(int layer) => LayerNameLookup.LayerToName(1, layer);

    public static PhysicsLayerMask GetMask(int layer) => new(LayerNameLookup.GetMask(layer));

    public static PhysicsLayerMask NamesToMask(params string[] names) => new(LayerNameLookup.GetMask(1, names));

    public static implicit operator uint(PhysicsLayerMask mask) => mask.Value;

    public static implicit operator PhysicsLayerMask(uint mask) => new(mask);
}
