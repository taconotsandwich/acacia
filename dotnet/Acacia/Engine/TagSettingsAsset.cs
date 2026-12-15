using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[IgnoreUnknownKeys]
[ProjectSettings("tags")]
public class TagSettingsAsset : AcaciaDataAsset
{
    public string[] tags = Array.Empty<string>();
}
