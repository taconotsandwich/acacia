using System.Threading;

namespace Acacia.Engine;

public enum Phase : byte
{
    Update = 0,
    FixedUpdate = 1,
    LateUpdate = 2,
    PostRender = 3,
}

/// <summary>
/// Static factory methods for gameplay coroutine awaitables.
/// Usage: <c>await Acacia.Seconds(2f);</c> or <c>await Acacia.NextFrame();</c>
/// </summary>
public static class Acacia
{
    [ThreadStatic]
    private static Phase _currentPhase;

    /// <summary>The ECS phase currently being executed by the script dispatcher.</summary>
    public static Phase CurrentPhase
    {
        get => _currentPhase;
        internal set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _currentPhase = value;
        }
    }

    /// <summary>Wait for a specified duration in seconds (using Time.DeltaTime accumulation).</summary>
    public static AcaciaAwaitable Seconds(float seconds, CancellationToken ct = default)
    {
        seconds = RuntimeReferenceGuards.RequireNonNegative(seconds, nameof(seconds));
        var cont = new TimeContinuation(seconds);
        ContinuationScheduler.Add(cont.CreatePending(ct));
        return new AcaciaAwaitable(cont);
    }

    /// <summary>Wait until the next frame.</summary>
    public static AcaciaAwaitable NextFrame(CancellationToken ct = default)
    {
        var cont = new FrameSkipContinuation(1);
        ContinuationScheduler.Add(cont.CreatePending(ct));
        return new AcaciaAwaitable(cont);
    }

    /// <summary>Wait until the next fixed update tick.</summary>
    public static AcaciaAwaitable NextFixedUpdate(CancellationToken ct = default)
    {
        var cont = new PhaseSignalContinuation(Phase.FixedUpdate);
        ContinuationScheduler.Add(cont.CreatePending(ct));
        return new AcaciaAwaitable(cont);
    }

    /// <summary>Wait until a predicate returns true.</summary>
    public static AcaciaAwaitable Until(Func<bool> predicate, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(predicate);
        var cont = new PredicateContinuation(predicate);
        ContinuationScheduler.Add(cont.CreatePending(ct));
        return new AcaciaAwaitable(cont);
    }

    /// <summary>Wait while a predicate remains true (resumes when it becomes false).</summary>
    public static AcaciaAwaitable While(Func<bool> predicate, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(predicate);
        return Until(() => !predicate(), ct);
    }

    /// <summary>Wait until the end of the current frame (after LateUpdate).</summary>
    public static AcaciaAwaitable EndOfFrame(CancellationToken ct = default)
    {
        var cont = new PhaseSignalContinuation(Phase.PostRender);
        ContinuationScheduler.Add(cont.CreatePending(ct));
        return new AcaciaAwaitable(cont);
    }
}

internal sealed class TimeContinuation : IContinuation
{
    private readonly float _duration;
    private float _elapsed;
    private PendingContinuation? _pending;

    public TimeContinuation(float duration)
    {
        duration = RuntimeReferenceGuards.RequireNonNegative(duration, nameof(duration));
        _duration = duration;
        _elapsed = 0f;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(() =>
        {
            _elapsed += Time.DeltaTime;
            return _elapsed >= _duration;
        }, ct: ct);
        return _pending;
    }

    public bool IsCompleted => _elapsed >= _duration;

    public void Register(Action continuation) => _pending?.Register(continuation);
}

internal sealed class FrameSkipContinuation : IContinuation
{
    private int _remaining;
    private PendingContinuation? _pending;

    public FrameSkipContinuation(int frames)
    {
        if (frames < 0)
            throw new ArgumentOutOfRangeException(nameof(frames), frames, "Frame count must be non-negative.");
        _remaining = frames;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(() =>
        {
            _remaining--;
            return _remaining <= 0;
        }, ct: ct);
        return _pending;
    }

    public bool IsCompleted => _remaining <= 0;

    public void Register(Action continuation) => _pending?.Register(continuation);
}

internal sealed class PredicateContinuation : IContinuation
{
    private readonly Func<bool> _predicate;
    private PendingContinuation? _pending;

    public PredicateContinuation(Func<bool> predicate)
    {
        ArgumentNullException.ThrowIfNull(predicate);
        _predicate = predicate;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(_predicate, ct: ct);
        return _pending;
    }

    public bool IsCompleted => _predicate();

    public void Register(Action continuation) => _pending?.Register(continuation);
}

internal sealed class PhaseSignalContinuation : IContinuation
{
    private readonly Phase _targetPhase;
    private bool _armed;
    private PendingContinuation? _pending;

    public PhaseSignalContinuation(Phase targetPhase)
    {
        EnumGuards.ThrowIfUndefined(targetPhase, nameof(targetPhase));
        _targetPhase = targetPhase;
        _armed = false;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(() =>
        {
            if (!_armed)
            {
                _armed = true;
                return false;
            }
            return Acacia.CurrentPhase == _targetPhase;
        }, ct: ct);
        return _pending;
    }

    public bool IsCompleted => _armed && Acacia.CurrentPhase == _targetPhase;

    public void Register(Action continuation) => _pending?.Register(continuation);
}
