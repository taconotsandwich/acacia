using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Threading;

namespace Acacia.Engine;

/// <summary>
/// Lightweight awaitable that avoids Task/ValueTask overhead.
/// Used for gameplay coroutines (wait for seconds, next frame, predicates).
/// </summary>
public readonly struct AcaciaAwaitable
{
    private readonly IContinuation _continuation;

    internal AcaciaAwaitable(IContinuation continuation) => _continuation = continuation;

    public Awaiter GetAwaiter() => new(_continuation);

    public readonly struct Awaiter : ICriticalNotifyCompletion
    {
        private readonly IContinuation _continuation;

        internal Awaiter(IContinuation continuation) => _continuation = continuation;

        public bool IsCompleted => _continuation.IsCompleted;

        public void GetResult()
        {
            if (_continuation is IExceptionContinuation exceptionContinuation)
                exceptionContinuation.GetResult();
        }

        public void OnCompleted(Action continuation) => _continuation.Register(continuation);
        public void UnsafeOnCompleted(Action continuation) => _continuation.Register(continuation);
    }
}

internal interface IContinuation
{
    bool IsCompleted { get; }
    void Register(Action continuation);
}

internal interface IExceptionContinuation
{
    void GetResult();
}

/// <summary>
/// Lightweight awaitable that returns a value without allocating a Task.
/// </summary>
public readonly struct AcaciaAwaitable<T>
{
    private readonly IResultContinuation<T> _continuation;

    internal AcaciaAwaitable(IResultContinuation<T> continuation) => _continuation = continuation;

    public Awaiter GetAwaiter() => new(_continuation);

    public readonly struct Awaiter : ICriticalNotifyCompletion
    {
        private readonly IResultContinuation<T> _continuation;

        internal Awaiter(IResultContinuation<T> continuation) => _continuation = continuation;

        public bool IsCompleted => _continuation.IsCompleted;

        public T GetResult() => _continuation.GetResult();

        public void OnCompleted(Action continuation) => _continuation.Register(continuation);
        public void UnsafeOnCompleted(Action continuation) => _continuation.Register(continuation);
    }
}

internal interface IResultContinuation<T> : IContinuation
{
    T GetResult();
}

internal sealed class CompletedContinuation : IContinuation
{
    public bool IsCompleted => true;
    public void Register(Action continuation) => continuation();
}

internal sealed class CompletedValueContinuation<T> : IResultContinuation<T>
{
    private readonly T _value;

    public CompletedValueContinuation(T value)
    {
        _value = value;
    }

    public bool IsCompleted => true;
    public void Register(Action continuation) => continuation();
    public T GetResult() => _value;
}

internal sealed class CompletedFuncValueContinuation<T> : IResultContinuation<T>
{
    private readonly Func<T> _value;

    public CompletedFuncValueContinuation(Func<T> value)
    {
        _value = value;
    }

    public bool IsCompleted => true;
    public void Register(Action continuation) => continuation();
    public T GetResult() => _value();
}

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
