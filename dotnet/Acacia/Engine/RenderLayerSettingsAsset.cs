using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[IgnoreUnknownKeys]
[ProjectSettings("render_layers")]
public class RenderLayerSettingsAsset : AcaciaDataAsset
{
    public string layer_names = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
}
