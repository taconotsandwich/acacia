namespace Acacia.Engine.Audio;

[Serializable]
public sealed class AudioSidechainConfig
{
    public string KeyBus = "";
    public float ThresholdDb = -24f;
    public float Ratio = 4f;
    public float AttackMs = 10f;
    public float ReleaseMs = 100f;
}
