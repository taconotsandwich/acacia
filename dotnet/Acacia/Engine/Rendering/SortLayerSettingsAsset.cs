using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>Project-wide ordered sort layers shared by 2D and world-space UI.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("sort_layers")]
[AssetCatalogType("acacia.render.sortlayersettings")]
public sealed class SortLayerSettingsAsset : AcaciaDataAsset
{
    public string[] layers = ["Default", "UI"];
}
