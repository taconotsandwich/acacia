using System.Runtime.ExceptionServices;

namespace Acacia.Engine;

internal sealed class DeferredValueContinuation<T> : IResultContinuation<T>
{
    private readonly Func<T> _factory;
    private int _frames;
    private bool _completed;
    private T _value = default!;
    private Exception? _exception;
    private PendingContinuation? _pending;

    public DeferredValueContinuation(Func<T> factory, int frames = 1)
    {
        _factory = factory;
        _frames = Math.Max(1, frames);
    }

    internal PendingContinuation CreatePending(CancellationToken ct = default)
    {
        _pending = new PendingContinuation(Tick, ct: ct);
        return _pending;
    }

    public bool IsCompleted => _completed;

    public void Register(Action continuation) => _pending?.Register(continuation);

    public T GetResult()
    {
        if (_exception != null)
            ExceptionDispatchInfo.Capture(_exception).Throw();

        if (!_completed)
            throw new InvalidOperationException("Awaitable result is not ready.");

        return _value;
    }

    private bool Tick()
    {
        if (_completed)
            return true;

        _frames--;
        if (_frames > 0)
            return false;

        try
        {
            _value = _factory();
        }
        catch (Exception ex)
        {
            _exception = ex;
        }

        _completed = true;
        return true;
    }
}
