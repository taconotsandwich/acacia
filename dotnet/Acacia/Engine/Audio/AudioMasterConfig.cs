namespace Acacia.Engine.Audio;

[Serializable]
public sealed class AudioMasterConfig
{
    public float VolumeDb;

    [SerializeField]
    internal AudioEffectPreset[] Effects = [];
}
