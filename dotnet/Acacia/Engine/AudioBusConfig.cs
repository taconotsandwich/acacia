namespace Acacia.Engine;

[Serializable]
public sealed class AudioBusConfig
{
    public string name = "";
    public uint? id;
    public string? parent;
    public float volume_db;
    public string? vca;
    public AudioEffectPreset[] effects = [];
    public AudioSidechainConfig? sidechain;
}
