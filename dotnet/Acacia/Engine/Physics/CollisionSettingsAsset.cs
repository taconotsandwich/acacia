using Acacia.Engine.Serialization;

namespace Acacia.Engine.Physics;

[IgnoreUnknownKeys]
[ProjectSettings("collision")]
[AssetCatalogType("acacia.app.collisionsettings")]
public sealed class CollisionSettingsAsset : AcaciaDataAsset
{
    public string LayerNames = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
    public Dictionary<string, CollisionFilter> Presets = new();
}
