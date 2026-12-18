using Acacia.Engine.Audio;

namespace Acacia.Engine.Timeline;

/// <summary>Where <see cref="AudioTrackBinder"/> starts a clip's voice.</summary>
internal interface ITimelineAudioOutput
{
    /// <summary>Throw unless <paramref name="target"/> can play a clip's voice.</summary>
    void Validate(EntityRef target);

    ITimelineAudioVoice Start(EntityRef target, AudioClipAsset sound, in AudioPlayOptions options);
}
