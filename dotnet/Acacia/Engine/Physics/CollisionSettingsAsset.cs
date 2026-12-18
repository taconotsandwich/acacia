using Acacia.Engine.Serialization;

namespace Acacia.Engine.Physics;

[IgnoreUnknownKeys]
[ProjectSettings("collision")]
public class CollisionSettingsAsset : AcaciaDataAsset
{
    public string LayerNames = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
    public Dictionary<string, CollisionPreset> Presets = new();
}
