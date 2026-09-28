namespace Acacia.Engine;

[ProjectSettings("collision")]
public class CollisionSettings : AcaciaData
{
    public string layer_names = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
    public Dictionary<string, CollisionPreset> presets = new();
}

public class CollisionPreset
{
    public uint membership = 1;
    public uint mask = uint.MaxValue;
}
