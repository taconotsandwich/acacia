
namespace Acacia.Engine;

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
    public static AcaciaAwaitable During(Func<bool> predicate, CancellationToken ct = default)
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
