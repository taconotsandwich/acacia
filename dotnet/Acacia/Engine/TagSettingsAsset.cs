using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[IgnoreUnknownKeys]
[ProjectSettings("tags")]
[AssetCatalogType("acacia.app.tagsettings")]
public class TagSettingsAsset : AcaciaDataAsset
{
    public string[] tags = Array.Empty<string>();
}
