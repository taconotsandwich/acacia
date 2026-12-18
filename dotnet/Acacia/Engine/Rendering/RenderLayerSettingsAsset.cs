using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

[IgnoreUnknownKeys]
[ProjectSettings("render_layers")]
public class RenderLayerSettingsAsset : AcaciaDataAsset
{
    public string LayerNames = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
}
