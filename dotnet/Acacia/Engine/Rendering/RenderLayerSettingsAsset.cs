using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

[IgnoreUnknownKeys]
[ProjectSettings("render_layers")]
[AssetCatalogType("acacia.app.renderlayersettings")]
public class RenderLayerSettingsAsset : AcaciaDataAsset
{
    public string LayerNames = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
}
