#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// The one playback a key holds. Its result is kept apart from the playback, since releasing a
/// playback reclaims the animator's copy and a stop under deferred commands applies later.
/// </summary>
internal sealed class KeyedPlayback
{
    private PlaybackResult _last = PlaybackResult.Unknown;

    internal TaskPlayback? Current { get; private set; }

    internal bool HeldByTask { get; set; }

    internal void Hold(TaskPlayback playback)
    {
        Current = playback;
        _last = PlaybackResult.Active;
    }

    internal PlaybackResult Read()
    {
        if (Current != null && _last == PlaybackResult.Active)
            _last = Current.Result;
        return _last;
    }

    internal void StopCurrent(PlaybackStop stop)
    {
        if (Read() != PlaybackResult.Active)
            return;
        Current!.Stop(stop);
        _last = PlaybackResult.Cancelled;
    }

    internal void ReleaseCurrent()
    {
        TaskPlayback? current = Current;
        Current = null;
        HeldByTask = false;
        current?.Release();
    }
}
