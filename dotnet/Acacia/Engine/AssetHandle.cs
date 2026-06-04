using System.Threading;

namespace Acacia.Engine;

public sealed class AssetHandle<T> : IDisposable where T : Asset
{
    private readonly AssetHandleState? _handle;
    private readonly bool _ownsHandle;
    private readonly T? _value;
    private readonly Func<AssetState>? _state;
    private readonly Func<float>? _progress;
    private readonly Func<string?>? _error;
    private bool _disposed;

    internal AssetHandle(
        AssetRef<T> asset,
        ulong handle,
        T? value = null,
        bool ownsHandle = true,
        Func<ulong, StatusCode>? release = null,
        Func<AssetState>? state = null,
        Func<float>? progress = null,
        Func<string?>? error = null)
    {
        Ref = asset;
        _handle = handle == 0 ? null : new AssetHandleState(handle, release);
        _ownsHandle = ownsHandle;
        _value = value;
        _state = state;
        _progress = progress;
        _error = error;
    }

    public AssetRef<T> Ref { get; }

    internal ulong RawHandle => _handle?.Handle ?? 0;

    internal ulong Handle => !_disposed && _handle is { IsDisposed: false } handle ? handle.Handle : 0;

    public AssetState State
    {
        get
        {
            EnsureNotDisposed();
            return _state?.Invoke() ?? (Handle == 0
                ? AssetState.Missing
                : (AssetState)(byte)NativeMethods.acacia_handle_state(Handle));
        }
    }

    public float Progress
    {
        get
        {
            EnsureNotDisposed();
            return _progress?.Invoke() ?? (Handle == 0 ? 0f : NativeMethods.acacia_handle_progress(Handle));
        }
    }

    public bool IsLoaded => State == AssetState.Loaded;

    public bool IsDone => IsTerminal(State);

    public bool HasFailed => State is AssetState.Failed or AssetState.Missing;

    public string? Error
    {
        get
        {
            EnsureNotDisposed();
            return _error?.Invoke() ?? GetNativeError();
        }
    }

    public T Asset
    {
        get
        {
            EnsureNotDisposed();
            if (_value == null)
                throw new InvalidOperationException($"Asset '{Ref}' has no managed instance.");
            return _value;
        }
    }

    public AcaciaAwaitable<T> Ready
    {
        get
        {
            EnsureNotDisposed();
            if (IsDone)
                return new AcaciaAwaitable<T>(
                    new CompletedFuncValueContinuation<T>(GetReadyResult));

            var continuation = new PredicateValueContinuation<T>(() => IsDone, GetReadyResult);
            ContinuationScheduler.Add(continuation.CreatePending());
            return new AcaciaAwaitable<T>(continuation);
        }
    }

    public void Dispose()
    {
        if (_disposed)
            return;

        if (_value is IDisposable disposable)
            disposable.Dispose();
        if (_ownsHandle)
            _handle?.Dispose();
        _disposed = true;
    }

    private T GetReadyResult()
    {
        var state = State;
        if (state == AssetState.Loaded)
            return Asset;

        var error = Error;
        throw new InvalidOperationException(
            error == null
                ? $"Asset '{Ref}' finished with state {state}."
                : $"Asset '{Ref}' finished with state {state}: {error}");
    }

    private unsafe string? GetNativeError()
    {
        var handle = Handle;
        if (handle == 0)
            return null;

        int len = NativeMethods.acacia_handle_error(handle, IntPtr.Zero, 0);
        if (len <= 0)
            return null;

        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = NativeMethods.acacia_handle_error(handle, (IntPtr)ptr, bytes.Length);
            if (required <= 0)
                return null;
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    private void EnsureNotDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(AssetHandle<T>));
    }

    private static bool IsTerminal(AssetState state) => state is
        AssetState.Loaded or
        AssetState.Failed or
        AssetState.Missing;
}

internal sealed class AssetHandleState : IDisposable
{
    private int _disposed;
    private readonly Func<ulong, StatusCode> _release;

    internal AssetHandleState(ulong handle, Func<ulong, StatusCode>? release = null)
    {
        Handle = handle;
        _release = release ?? NativeMethods.acacia_handle_release;
    }

    internal ulong Handle { get; }

    internal bool IsDisposed => Volatile.Read(ref _disposed) != 0;

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0 && Handle != 0)
            _release(Handle);
    }
}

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
