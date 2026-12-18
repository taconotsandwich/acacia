namespace Acacia.Engine.Audio;

/// <summary>
/// A bus id that must never be reused, so constants compiled against a removed bus cannot name another.
/// </summary>
[Serializable]
public sealed class AudioRetiredBusConfig
{
    public uint Id;
    public string? Name;
    public string? Replacement;
}
