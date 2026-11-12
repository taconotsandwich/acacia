using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[IgnoreUnknownKeys]
[ProjectSettings("tags")]
public class TagSettings : AcaciaData
{
    public string[] tags = Array.Empty<string>();
}
