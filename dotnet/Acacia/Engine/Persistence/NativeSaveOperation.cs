using System.Collections.Concurrent;
using System.Runtime.ExceptionServices;

namespace Acacia.Engine.Persistence;

/// <summary>
/// A save slot or options operation that runs on the store's worker behind a native handle, which
/// the <c>acacia_save_async_*</c> exports complete. <see cref="Tick"/> takes the result of every
/// finished operation on the script thread, and code awaiting one resumes in the same frame's
/// <see cref="ContinuationScheduler.Tick"/>.
/// </summary>
internal sealed class NativeSaveOperation : IContinuation, IExceptionContinuation
{
    private static readonly ConcurrentDictionary<ulong, NativeSaveOperation> Running = new();

    private readonly ulong _handle;
    private readonly TaskCompletionSource<NativeSaveResult> _completion = new(
        TaskCreationOptions.RunContinuationsAsynchronously
    );
    private Action? _onFinished;
    private NativeSaveResult _result;
    private Exception? _error;
    private volatile bool _finished;
    private PendingContinuation? _pending;

    private NativeSaveOperation(ulong handle, Action? onFinished)
    {
        _handle = handle;
        _onFinished = onFinished;
    }

    public bool IsCompleted => _finished;

    /// <summary>
    /// Track the operation a native call started behind <paramref name="handle"/>. A zero handle
    /// means it did not start, and throws with <paramref name="message"/> and the native error.
    /// </summary>
    internal static NativeSaveOperation Track(ulong handle, string message, Action? onFinished = null)
    {
        if (handle == 0)
            throw new InvalidOperationException(global::Acacia.Engine.NativeErrors.Describe(message));

        var operation = new NativeSaveOperation(handle, onFinished);
        if (!Running.TryAdd(handle, operation))
        {
            _ = global::Acacia.Engine.NativeMethods.acacia_save_async_dispose(handle);
            throw new InvalidOperationException("Save async operation handle collision.");
        }

        return operation;
    }

    /// <summary>Take the result of every tracked operation the store has finished.</summary>
    internal static void Tick()
    {
        foreach (KeyValuePair<ulong, NativeSaveOperation> running in Running)
            running.Value.TryFinish();
    }

    /// <summary>
    /// Stop tracking every operation. Leaving Play discards their native handles, and their
    /// awaiting code with the pending continuations.
    /// </summary>
    internal static void ForgetAll() => Running.Clear();

    /// <summary>An awaitable that finishes with the operation and throws its error.</summary>
    internal AcaciaAwaitable Awaitable(CancellationToken cancellationToken)
    {
        _pending = new PendingContinuation(() => _finished, ct: cancellationToken);
        ContinuationScheduler.Add(_pending);
        return new AcaciaAwaitable(this);
    }

    /// <summary>
    /// An awaitable that finishes with the operation and hands back what <paramref name="read"/>
    /// makes of its result, or throws its error.
    /// </summary>
    internal AcaciaAwaitable<T> Awaitable<T>(Func<NativeSaveResult, T> read, CancellationToken cancellationToken)
    {
        var continuation = new PredicateValueContinuation<T>(() => _finished, () => read(Result()));
        ContinuationScheduler.Add(continuation.CreatePending(cancellationToken));
        return new AcaciaAwaitable<T>(continuation);
    }

    internal Task<NativeSaveResult> WaitAsync(CancellationToken cancellationToken) =>
        _completion.Task.WaitAsync(cancellationToken);

    internal void ObserveFaults()
    {
        _completion.Task.ContinueWith(
            static task => _ = task.Exception,
            CancellationToken.None,
            TaskContinuationOptions.OnlyOnFaulted | TaskContinuationOptions.ExecuteSynchronously,
            TaskScheduler.Default
        );
    }

    public void Register(Action continuation) => _pending?.Register(continuation);

    void IExceptionContinuation.GetResult() => _ = Result();

    private NativeSaveResult Result()
    {
        if (!_finished)
            throw new InvalidOperationException("The save operation has not finished.");
        if (_error is not null)
            ExceptionDispatchInfo.Throw(_error);
        return _result;
    }

    private void TryFinish()
    {
        if (
            !SaveSystem.ReadNativeBoolByte(
                global::Acacia.Engine.NativeMethods.acacia_save_async_is_complete(_handle),
                "save async completion"
            )
        )
        {
            return;
        }
        if (!Running.TryRemove(_handle, out _))
            return;

        try
        {
            _result = TakeResult();
        }
        catch (Exception ex)
        {
            _error = ex;
        }
        _finished = true;

        if (_error is null)
            _completion.TrySetResult(_result);
        else
            _completion.TrySetException(_error);
        Action? onFinished = _onFinished;
        _onFinished = null;
        onFinished?.Invoke();
    }

    private unsafe NativeSaveResult TakeResult()
    {
        uint required = 0;
        uint schemaVersion = 0;
        byte boolValue = 0;
        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_async_take(
            _handle,
            IntPtr.Zero,
            0,
            (IntPtr)(&required),
            (IntPtr)(&schemaVersion),
            (IntPtr)(&boolValue)
        );

        if (status == StatusCode.ComponentNotFound)
        {
            global::Acacia.Engine.NativeMethods.acacia_error_clear();
            return NativeSaveResult.Missing;
        }
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                global::Acacia.Engine.NativeErrors.Describe("Failed to take save async result", status)
            );

        if (required == 0)
        {
            return new NativeSaveResult(
                true,
                Array.Empty<byte>(),
                checked((int)schemaVersion),
                SaveSystem.ReadNativeBoolByte(boolValue, "save async result")
            );
        }

        var bytes = new byte[required];
        fixed (byte* ptr = bytes)
        {
            status = global::Acacia.Engine.NativeMethods.acacia_save_async_take(
                _handle,
                (IntPtr)ptr,
                required,
                (IntPtr)(&required),
                (IntPtr)(&schemaVersion),
                (IntPtr)(&boolValue)
            );
        }

        if (status == StatusCode.ComponentNotFound)
        {
            global::Acacia.Engine.NativeMethods.acacia_error_clear();
            return NativeSaveResult.Missing;
        }
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                global::Acacia.Engine.NativeErrors.Describe("Failed to take save async result", status)
            );

        if (required < bytes.Length)
            Array.Resize(ref bytes, checked((int)required));

        return new NativeSaveResult(
            true,
            bytes,
            checked((int)schemaVersion),
            SaveSystem.ReadNativeBoolByte(boolValue, "save async result")
        );
    }
}
