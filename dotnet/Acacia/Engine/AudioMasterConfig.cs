namespace Acacia.Engine;

[Serializable]
public sealed class AudioMasterConfig
{
    public float VolumeDb;
    public AudioEffectPreset[] Effects = [];
}
