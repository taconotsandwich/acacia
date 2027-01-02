using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>The gameplay tags of the project.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("tags")]
[AssetCatalogType("acacia.app.tagsettings")]
public sealed class TagSettingsAsset : AcaciaDataAsset
{
    /// <summary>The registered tags, as dot-separated names.</summary>
    public string[] Tags = Array.Empty<string>();
}
