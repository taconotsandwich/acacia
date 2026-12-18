namespace Acacia.Engine.Audio;

[Serializable]
public sealed class AudioBusConfig
{
    public string Name = "";
    public uint? Id;
    public string? Parent;
    public float VolumeDb;
    public string? Vca;
    public AudioEffectPreset[] Effects = [];
    public AudioSidechainConfig? Sidechain;
}
