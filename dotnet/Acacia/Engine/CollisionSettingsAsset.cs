using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[IgnoreUnknownKeys]
[ProjectSettings("collision")]
public class CollisionSettingsAsset : AcaciaDataAsset
{
    public string layer_names = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
    public Dictionary<string, CollisionPreset> presets = new();
}

[Serializable]
public class CollisionPreset
{
    public uint membership = 1;
    public uint mask = uint.MaxValue;
}
