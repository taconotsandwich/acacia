using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>Project-wide input log configuration.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("input")]
public class InputSettingsAsset : AcaciaDataAsset
{
    /// <summary>Maximum number of input events retained in the per-frame input log.</summary>
    public int log_capacity = 120;
}
