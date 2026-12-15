
namespace Acacia.Engine;

internal sealed class PendingContinuation
{
    private readonly Func<bool> _predicate;
    private Action? _callback;

    /// <summary>Entity this continuation is bound to (0 = unbound).</summary>
    public ulong EntityBits { get; }

    /// <summary>Cancellation token for early termination.</summary>
    public CancellationToken CancellationToken { get; }
    internal CancellationToken ScopeCancellationToken { get; set; }

    public PendingContinuation(Func<bool> predicate, ulong entityBits = 0,
        CancellationToken ct = default)
    {
        _predicate = predicate;
        EntityBits = entityBits;
        CancellationToken = ct;
    }

    public bool IsReady() => _predicate();

    public void Register(Action callback) => _callback = callback;

    public void Invoke() => _callback?.Invoke();
}
