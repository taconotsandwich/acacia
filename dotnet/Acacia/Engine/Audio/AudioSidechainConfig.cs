namespace Acacia.Engine.Audio;

[Serializable]
public sealed class AudioSidechainConfig
{
    public string KeyBus = "";
    public float ThresholdDb = -24f;
    public float Ratio = 4f;
    public float AttackSeconds = 0.01f;
    public float ReleaseSeconds = 0.1f;
}
