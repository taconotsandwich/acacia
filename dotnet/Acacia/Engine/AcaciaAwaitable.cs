using System.Runtime.CompilerServices;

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

    [NoRustTwin("C# await pattern; Rust uses Future.")]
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

/// <summary>
/// Lightweight awaitable that returns a value without allocating a Task.
/// </summary>
public readonly struct AcaciaAwaitable<T>
{
    private readonly IResultContinuation<T> _continuation;

    internal AcaciaAwaitable(IResultContinuation<T> continuation) => _continuation = continuation;

    public Awaiter GetAwaiter() => new(_continuation);

    [NoRustTwin("C# await pattern; Rust uses Future.")]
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
