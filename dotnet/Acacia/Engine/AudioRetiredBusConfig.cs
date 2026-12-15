namespace Acacia.Engine;

/// <summary>
/// A bus id that must never be reused, so constants compiled against a removed bus cannot name another.
/// </summary>
[Serializable]
public sealed class AudioRetiredBusConfig
{
    public uint id;
    public string? name;
    public string? replacement;
}
