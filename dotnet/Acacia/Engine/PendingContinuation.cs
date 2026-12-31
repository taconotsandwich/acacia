namespace Acacia.Engine;

internal sealed class PendingContinuation
{
    // Marks a continuation the scheduler found ready and retired. An awaiter on
    // another thread can register after that tick; its callback is then handed
    // back to the scheduler so it still runs on the script thread.
    private static readonly Action Retired = static () => { };

    private readonly Func<bool> _predicate;
    private Action? _callback;

    /// <summary>Entity this continuation is bound to (0 = unbound).</summary>
    public ulong EntityBits { get; }

    /// <summary>Cancellation token for early termination.</summary>
    public CancellationToken CancellationToken { get; }
    internal CancellationToken ScopeCancellationToken { get; set; }

    /// <summary>The phase whose tick evaluates the predicate.</summary>
    internal Phase Phase { get; }

    public PendingContinuation(
        Func<bool> predicate,
        ulong entityBits = 0,
        CancellationToken ct = default,
        Phase phase = Phase.EarlyUpdate
    )
    {
        _predicate = predicate;
        EntityBits = entityBits;
        CancellationToken = ct;
        Phase = phase;
    }

    public bool IsReady() => _predicate();

    public void Register(Action callback)
    {
        if (ReferenceEquals(Interlocked.Exchange(ref _callback, callback), Retired))
            ContinuationScheduler.Add(this);
    }

    public void Invoke() => Interlocked.Exchange(ref _callback, Retired)?.Invoke();
}
