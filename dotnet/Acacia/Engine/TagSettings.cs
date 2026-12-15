using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[IgnoreUnknownKeys]
[ProjectSettings("tags")]
public class TagSettings : AcaciaDataAsset
{
    public string[] tags = Array.Empty<string>();
}
