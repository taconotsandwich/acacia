namespace Acacia.Engine;

[Serializable]
public sealed class AudioSendConfig
{
    public string source = "";
    public string target = "";
    public float level;
    public AudioSendTap tap = AudioSendTap.PostFader;
}
