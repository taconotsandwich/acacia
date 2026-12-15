#nullable enable

namespace Acacia.Engine.Animation;

internal sealed class AnimationTaskState
{
    internal Dictionary<AnimatorTarget, EntityRef> Targets { get; } = new();

    internal Dictionary<PlaybackKey, KeyedPlayback> Playbacks { get; } = new();

    internal AnimationTaskFailure? LastFailure { get; set; }

    internal KeyedPlayback Keyed(PlaybackKey key)
    {
        if (!Playbacks.TryGetValue(key, out KeyedPlayback? state))
        {
            state = new KeyedPlayback();
            Playbacks[key] = state;
        }

        return state;
    }
}
