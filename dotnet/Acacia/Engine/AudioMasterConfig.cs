namespace Acacia.Engine;

[Serializable]
public sealed class AudioMasterConfig
{
    public float volume_db;
    public AudioEffectPreset[] effects = [];
}
