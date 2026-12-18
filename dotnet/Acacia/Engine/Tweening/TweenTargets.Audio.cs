using Acacia.Engine.Audio;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    public static TweenTarget<float> AudioVolume(AudioVoice voice) => AudioTarget(voice, "audio_volume");

    public static TweenTarget<float> AudioPitch(AudioVoice voice) => AudioTarget(voice, "audio_pitch");

    private static TweenTarget<float> AudioTarget(AudioVoice voice, string kind)
    {
        if (voice.Id.IsEmpty)
            throw TweenErrors.Create(TweenError.MissingBinding, "An audio target needs a voice.");
        return new(new(default, Adapter: new(kind, voice.Id.NativeValue)));
    }
}
