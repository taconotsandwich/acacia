using System.Runtime.ExceptionServices;

namespace Acacia.Engine;

internal sealed class DeferredActionContinuation : IContinuation, IExceptionContinuation
{
    private readonly Action _action;
    private int _frames;
    private bool _completed;
    private Exception? _exception;
    private PendingContinuation? _pending;

    public DeferredActionContinuation(Action action, int frames = 1)
    {
        _action = action;
        _frames = Math.Max(1, frames);
    }

    internal PendingContinuation CreatePending(CancellationToken ct = default)
    {
        _pending = new PendingContinuation(Tick, ct: ct);
        return _pending;
    }

    public bool IsCompleted => _completed;

    public void Register(Action continuation) => _pending?.Register(continuation);

    public void GetResult()
    {
        if (_exception != null)
            ExceptionDispatchInfo.Capture(_exception).Throw();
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
            _action();
        }
        catch (Exception ex)
        {
            _exception = ex;
        }

        _completed = true;
        return true;
    }
}
