namespace Acacia.Engine.Audio;

[Serializable]
public sealed class AudioMasterConfig
{
    public float VolumeDb;
    public AudioEffectPreset[] Effects = [];
}
