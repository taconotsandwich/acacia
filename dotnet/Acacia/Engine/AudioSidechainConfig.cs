namespace Acacia.Engine;

[Serializable]
public sealed class AudioSidechainConfig
{
    public string key_bus = "";
    public float threshold_db = -24f;
    public float ratio = 4f;
    public float attack_ms = 10f;
    public float release_ms = 100f;
}
