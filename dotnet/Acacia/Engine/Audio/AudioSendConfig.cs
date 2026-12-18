namespace Acacia.Engine.Audio;

[Serializable]
public sealed class AudioSendConfig
{
    public string Source = "";
    public string Target = "";
    public float Level;
    public AudioSendTap Tap = AudioSendTap.PostFader;
}
