using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[IgnoreUnknownKeys]
[ProjectSettings("render_layers")]
public class RenderLayerSettings : AcaciaDataAsset
{
    public string layer_names = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
}
