namespace Acacia.Engine.Audio;

[Serializable]
public sealed class AudioBusConfig
{
    public string Name = "";
    public uint? Id;
    public string? Parent;
    public float VolumeDb;
    public string? Vca;

    [SerializeField]
    internal AudioEffectPreset[] Effects = [];
    public AudioSidechainConfig? Sidechain;
}
