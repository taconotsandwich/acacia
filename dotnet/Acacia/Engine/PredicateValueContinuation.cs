
namespace Acacia.Engine;

internal sealed class PredicateValueContinuation<T> : IResultContinuation<T>
{
    private readonly Func<bool> _predicate;
    private readonly Func<T> _value;
    private PendingContinuation? _pending;

    public PredicateValueContinuation(Func<bool> predicate, Func<T> value)
    {
        _predicate = predicate;
        _value = value;
    }

    internal PendingContinuation CreatePending(CancellationToken ct = default)
    {
        _pending = new PendingContinuation(_predicate, ct: ct);
        return _pending;
    }

    public bool IsCompleted => _predicate();

    public void Register(Action continuation) => _pending?.Register(continuation);

    public T GetResult() => _value();
}
