using System.Threading;
using System.Threading.Tasks;

namespace Acacia.Engine.Tweening;

/// <summary>
/// Fluent builder for sequenced and parallel tween playback. Mirrors the spec
/// in 7f section 6.4. The sequence does not own the tweens it references --
/// callers create handles via <see cref="Tween"/> and pass them to
/// <see cref="Append"/>, <see cref="Join"/>, or <see cref="AppendInterval"/>.
///
/// Playback is driven once per frame by <see cref="TweenSequenceRunner.Tick"/>,
/// which <see cref="TweenPlugin.Tick"/> dispatches as part of the standard frame
/// drain. The runner polls each handle through <see cref="ITweenLifeProbe"/>
/// (default: <see cref="TweenHandle.IsActive"/>) and advances the sequence when
/// the current parallel group reports no live handles.
///
/// Allocation profile: one <see cref="System.Collections.Generic.List{T}"/> per
/// <see cref="Create"/>, and -- for <see cref="PlayAsync"/> only -- one
/// <see cref="TaskCompletionSource{TResult}"/> per playback. Per-frame ticks are
/// GC-free.
/// </summary>
public sealed class TweenSequence
{
    private enum SequenceMode : byte
    {
        Sequential,
        Parallel,
        Interval,
    }

    private readonly record struct SequenceEntry(
        TweenHandle Handle,
        SequenceMode Mode,
        float Interval);

    private readonly List<SequenceEntry> _entries = new();
    private SequencePlayback? _playback;

    private TweenSequence() { }

    public static TweenSequence Create() => new();

    /// <summary>Appends a tween that begins after the previous group completes.</summary>
    public TweenSequence Append(TweenHandle handle)
    {
        ThrowIfPlaying();
        TweenGuards.RequireHandle(handle, nameof(handle));
        _entries.Add(new SequenceEntry(handle, SequenceMode.Sequential, 0f));
        return this;
    }

    /// <summary>Appends a fixed delay (seconds) inserted between groups.</summary>
    public TweenSequence AppendInterval(float seconds)
    {
        ThrowIfPlaying();
        TweenGuards.RequireDelay(seconds, nameof(seconds));
        _entries.Add(new SequenceEntry(TweenHandle.Invalid, SequenceMode.Interval, seconds));
        return this;
    }

    /// <summary>Joins a tween to run in parallel with the most recent Append.</summary>
    public TweenSequence Join(TweenHandle handle)
    {
        ThrowIfPlaying();
        TweenGuards.RequireHandle(handle, nameof(handle));
        _entries.Add(new SequenceEntry(handle, SequenceMode.Parallel, 0f));
        return this;
    }

    /// <summary>
    /// Plays the sequence and returns a <see cref="ValueTask"/> that completes
    /// when the last group finishes. Honors <paramref name="ct"/> by killing
    /// any remaining live handles and completing the task in a canceled state.
    /// </summary>
    /// <remarks>
    /// The returned task is backed by a <see cref="TaskCompletionSource{TResult}"/>
    /// (one allocation per sequence start). The spec sketches a struct awaiter
    /// implementing <see cref="System.Threading.Tasks.Sources.IValueTaskSource"/>;
    /// the simpler form is used here because per-frame updates remain GC-free
    /// and the allocation only occurs once per playback.
    /// </remarks>
    public ValueTask PlayAsync(CancellationToken ct = default)
    {
        if (_playback != null)
            throw new InvalidOperationException("TweenSequence is already playing.");

        if (_entries.Count == 0)
            return ValueTask.CompletedTask;

        var tcs = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        _playback = StartPlayback(tcs, ct);
        return new ValueTask(tcs.Task);
    }

    /// <summary>
    /// Fire-and-forget playback. The sequence self-deregisters from the runner
    /// when the last group completes. No awaiter is created.
    /// </summary>
    public void Play()
    {
        if (_playback != null)
            throw new InvalidOperationException("TweenSequence is already playing.");

        if (_entries.Count == 0)
            return;

        _playback = StartPlayback(awaiter: null, ct: default);
    }

    /// <summary>
    /// Kills every still-active handle in the sequence. If a play is in flight,
    /// the running <see cref="PlayAsync"/> task completes successfully on the
    /// next tick; <see cref="Play"/> simply ends.
    /// </summary>
    public void Kill()
    {
        SequencePlayback? playback = _playback;
        if (playback != null)
        {
            playback.RequestKill();
            return;
        }

        // Not playing -- kill anything the caller already created.
        ITweenLifeProbe probe = TweenSequenceRunner.LifeProbe;
        foreach (var entry in _entries)
            if (entry.Mode != SequenceMode.Interval && probe.IsAlive(entry.Handle))
                probe.Kill(entry.Handle);
    }

    private SequencePlayback StartPlayback(TaskCompletionSource<bool>? awaiter, CancellationToken ct)
    {
        var playback = new SequencePlayback(this, awaiter, ct);
        TweenSequenceRunner.Register(playback);
        return playback;
    }

    private void ThrowIfPlaying()
    {
        if (_playback != null)
            throw new InvalidOperationException(
                "Cannot mutate a TweenSequence after Play/PlayAsync has been called.");
    }

    internal void OnPlaybackEnded(SequencePlayback playback)
    {
        if (ReferenceEquals(_playback, playback))
            _playback = null;
    }

    internal sealed class SequencePlayback
    {
        private readonly TweenSequence _owner;
        private readonly TaskCompletionSource<bool>? _awaiter;
        private readonly CancellationToken _ct;
        private CancellationTokenRegistration _ctRegistration;
        private int _index;
        private int _groupEnd;
        private float _intervalRemaining;
        private volatile bool _killed;
        private volatile bool _canceled;
        private volatile bool _completed;

        internal SequencePlayback(
            TweenSequence owner,
            TaskCompletionSource<bool>? awaiter,
            CancellationToken ct)
        {
            _owner = owner;
            _awaiter = awaiter;
            _ct = ct;

            if (ct.CanBeCanceled)
            {
                _ctRegistration = ct.Register(static state =>
                {
                    var playback = (SequencePlayback)state!;
                    playback.RequestCancellation();
                }, this);
            }
        }

        internal bool IsCompleted => _completed;

        internal void RequestKill()
        {
            if (_completed)
                return;

            _killed = true;
            KillRemainingHandles();
        }

        private void RequestCancellation()
        {
            if (_completed)
                return;

            _canceled = true;
            _killed = true;
        }

        private void KillRemainingHandles()
        {
            ITweenLifeProbe probe = TweenSequenceRunner.LifeProbe;
            var entries = _owner._entries;
            for (int i = _index; i < entries.Count; i++)
            {
                var entry = entries[i];
                if (entry.Mode == SequenceMode.Interval)
                    continue;
                if (probe.IsAlive(entry.Handle))
                    probe.Kill(entry.Handle);
            }
        }

        internal void Tick(float deltaTime)
        {
            TweenGuards.RequireDeltaTime(deltaTime, nameof(deltaTime));

            if (_completed)
                return;

            // Cancellation callbacks only mark state. Perform native kills here on the
            // engine thread before finalizing the canceled playback.
            if (_killed)
            {
                if (_canceled)
                    KillRemainingHandles();
                EndPlayback();
                return;
            }

            ITweenLifeProbe probe = TweenSequenceRunner.LifeProbe;
            var entries = _owner._entries;

            while (_index < entries.Count)
            {
                // Set up the current parallel group if not started.
                if (_groupEnd <= _index)
                {
                    _groupEnd = ComputeGroupEnd(entries, _index);
                    _intervalRemaining = entries[_index].Mode == SequenceMode.Interval
                        ? entries[_index].Interval
                        : 0f;
                }

                if (entries[_index].Mode == SequenceMode.Interval)
                {
                    _intervalRemaining -= deltaTime;
                    if (_intervalRemaining > 0f)
                        return; // Wait until the interval elapses.

                    // Advance past this single-entry interval group.
                    _index = _groupEnd;
                    _groupEnd = _index;
                    continue;
                }

                // Non-interval group: poll every entry; advance when all dead.
                bool anyAlive = false;
                for (int i = _index; i < _groupEnd; i++)
                {
                    if (probe.IsAlive(entries[i].Handle))
                    {
                        anyAlive = true;
                        break;
                    }
                }

                if (anyAlive)
                    return; // Wait for the group to finish.

                _index = _groupEnd;
                _groupEnd = _index;
            }

            EndPlayback();
        }

        private static int ComputeGroupEnd(IReadOnlyList<SequenceEntry> entries, int start)
        {
            // Interval entries are always their own group.
            if (entries[start].Mode == SequenceMode.Interval)
                return start + 1;

            int end = start + 1;
            while (end < entries.Count && entries[end].Mode == SequenceMode.Parallel)
                end++;
            return end;
        }

        private void EndPlayback()
        {
            if (_completed)
                return;
            _completed = true;
            _ctRegistration.Dispose();
            _owner.OnPlaybackEnded(this);

            if (_awaiter != null)
            {
                if (_canceled)
                    _awaiter.TrySetCanceled(_ct);
                else
                    _awaiter.TrySetResult(true);
            }
        }

        internal void AbandonForPlayExit()
        {
            if (_completed)
                return;

            _completed = true;
            try
            {
                _ctRegistration.Dispose();
            }
            finally
            {
                _ctRegistration = default;
                _owner.OnPlaybackEnded(this);
            }
        }
    }
}

/// <summary>
/// Polling abstraction for sequence-driven tween liveness. The default
/// implementation calls <see cref="TweenHandle.IsActive"/> and
/// <see cref="TweenHandle.Kill"/>; tests swap in a fake to drive a sequence
/// without a live native bridge.
/// </summary>
internal interface ITweenLifeProbe
{
    bool IsAlive(TweenHandle handle);
    void Kill(TweenHandle handle);
}

internal sealed class NativeTweenLifeProbe : ITweenLifeProbe
{
    public bool IsAlive(TweenHandle handle)
    {
        if (handle == TweenHandle.Invalid)
            return false;
        return handle.IsActive();
    }

    public void Kill(TweenHandle handle)
    {
        if (handle == TweenHandle.Invalid)
            return;
        handle.Kill();
    }
}

/// <summary>
/// Per-frame driver for active <see cref="TweenSequence"/> playbacks. Enrolled
/// playbacks are polled in registration order; completed playbacks are removed
/// in a single sweep at the end of each <see cref="Tick"/>.
/// </summary>
public static class TweenSequenceRunner
{
    private static readonly List<TweenSequence.SequencePlayback> _playbacks = new();
    private static ITweenLifeProbe _lifeProbe = new NativeTweenLifeProbe();

    /// <summary>Currently installed probe. Tests may swap this seam.</summary>
    internal static ITweenLifeProbe LifeProbe
    {
        get => _lifeProbe;
        set => _lifeProbe = value ?? throw new ArgumentNullException(nameof(value));
    }

    /// <summary>Reset the probe to the default native implementation.</summary>
    internal static void ResetLifeProbeForTesting() => _lifeProbe = new NativeTweenLifeProbe();

    /// <summary>Active playback count -- exposed for tests and diagnostics.</summary>
    public static int ActiveCount => _playbacks.Count;

    internal static void Register(TweenSequence.SequencePlayback playback)
    {
        _playbacks.Add(playback);
    }

    /// <summary>
    /// Advance every enrolled playback by <paramref name="deltaTime"/> seconds
    /// and drop the ones that completed.
    /// </summary>
    public static void Tick(float deltaTime)
    {
        TweenGuards.RequireDeltaTime(deltaTime, nameof(deltaTime));

        if (_playbacks.Count == 0)
            return;

        // Iterate by index so playbacks created during a tick (rare but legal
        // when a callback chains another sequence) are picked up next frame.
        for (int i = 0; i < _playbacks.Count; i++)
            _playbacks[i].Tick(deltaTime);

        // Compact in place.
        int write = 0;
        for (int read = 0; read < _playbacks.Count; read++)
        {
            if (!_playbacks[read].IsCompleted)
            {
                if (write != read)
                    _playbacks[write] = _playbacks[read];
                write++;
            }
        }

        if (write < _playbacks.Count)
            _playbacks.RemoveRange(write, _playbacks.Count - write);
    }

    internal static void ResetForPlayExit()
    {
        TweenSequence.SequencePlayback[] playbacks = _playbacks.ToArray();
        _playbacks.Clear();

        List<Exception>? failures = null;
        List<TweenSequence.SequencePlayback>? retained = null;
        foreach (TweenSequence.SequencePlayback playback in playbacks)
        {
            try
            {
                playback.AbandonForPlayExit();
            }
            catch (Exception ex)
            {
                (failures ??= new List<Exception>()).Add(ex);
                (retained ??= new List<TweenSequence.SequencePlayback>()).Add(playback);
            }
        }

        if (retained is not null)
            _playbacks.AddRange(retained);

        if (failures is not null)
            throw new AggregateException("One or more tween playbacks could not be abandoned.", failures);
    }

    /// <summary>Drop all enrolled playbacks without finalizing them. Test-only.</summary>
    internal static void ClearForTesting() => ResetForPlayExit();
}
