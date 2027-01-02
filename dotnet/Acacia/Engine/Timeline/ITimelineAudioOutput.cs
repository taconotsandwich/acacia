using Acacia.Engine.Audio;

namespace Acacia.Engine.Timeline;

/// <summary>Where <see cref="AudioTrackBinder"/> starts a clip's voice.</summary>
internal interface ITimelineAudioOutput
{
    /// <summary>Throw unless <paramref name="target"/> can play a clip's voice.</summary>
    void Validate(Entity target);

    /// <summary>
    /// Plays with the settings of <paramref name="target"/>, from <paramref name="startTime"/> seconds into the sound
    /// and at <paramref name="rate"/> when the clip gives one.
    /// </summary>
    ITimelineAudioVoice Start(Entity target, AudioClipAsset sound, float startTime, float? rate);
}
