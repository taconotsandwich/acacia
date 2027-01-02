using Acacia.Engine.Serialization;

namespace Acacia.Engine.Input;

/// <summary>Project-wide input log configuration.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("input")]
[AssetCatalogType("acacia.input.inputsettings")]
public sealed class InputSettingsAsset : AcaciaDataAsset
{
    /// <summary>Maximum number of input events retained in the per-frame input log.</summary>
    public int LogCapacity = 120;
}
