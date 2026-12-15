
namespace Acacia.Engine;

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
