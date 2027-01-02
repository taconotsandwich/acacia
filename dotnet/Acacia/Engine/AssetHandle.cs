namespace Acacia.Engine;

public sealed class AssetHandle<T> : IDisposable
    where T : Asset
{
    private readonly AssetHandleState? _handle;
    private readonly bool _ownsHandle;
    private readonly T? _value;
    private readonly Func<AssetState>? _state;
    private readonly Func<float>? _progress;
    private readonly Func<string?>? _error;
    private readonly Func<byte[]>? _bytes;
    private readonly Func<string>? _text;
    private bool _disposed;

    internal AssetHandle(
        AssetRef<T> asset,
        ulong handle,
        T? value = null,
        bool ownsHandle = true,
        Func<ulong, StatusCode>? release = null,
        Func<AssetState>? state = null,
        Func<float>? progress = null,
        Func<string?>? error = null,
        Func<byte[]>? bytes = null,
        Func<string>? text = null
    )
    {
        AssetRef = asset;
        _handle = handle == 0 ? null : new AssetHandleState(handle, release);
        _ownsHandle = ownsHandle;
        _value = value;
        _state = state;
        _progress = progress;
        _error = error;
        _bytes = bytes;
        _text = text;
    }

    public AssetRef<T> AssetRef { get; }

    internal ulong RawHandle => _handle?.Handle ?? 0;

    internal ulong Handle => !_disposed && _handle is { IsDisposed: false } handle ? handle.Handle : 0;

    public AssetState State
    {
        get
        {
            EnsureNotDisposed();
            return _state is { } state ? AssetRuntimeGuards.RequireState(state(), "asset state")
                : Handle == 0 ? AssetState.Missing
                : AssetRuntimeGuards.RequireState(
                    NativeMethods.acacia_asset_handle_state(Handle),
                    "native asset handle state"
                );
        }
    }

    public float Progress
    {
        get
        {
            EnsureNotDisposed();
            return AssetRuntimeGuards.RequireProgress(
                _progress?.Invoke() ?? (Handle == 0 ? 0f : NativeMethods.acacia_asset_handle_progress(Handle)),
                "asset load progress"
            );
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
                throw new InvalidOperationException($"Asset '{AssetRef}' has no managed instance.");
            return _value;
        }
    }

    /// <summary>The bytes of the asset.</summary>
    public ReadOnlyMemory<byte> Bytes
    {
        get
        {
            EnsureNotDisposed();
            if (_bytes is { } bytes)
                return bytes();
            if (_value is BytesAsset bytesAsset)
                return bytesAsset.Bytes;
            var handle = Handle;
            if (handle == 0)
                throw new InvalidOperationException($"Asset '{AssetRef}' has no binary payload.");
            return ReadNativeBytes(handle);
        }
    }

    public string Text
    {
        get
        {
            EnsureNotDisposed();
            if (_text is { } text)
                return text();
            if (_value is TextAsset textAsset)
                return textAsset.Text;
            var handle = Handle;
            if (handle == 0)
                throw new InvalidOperationException($"Asset '{AssetRef}' has no text payload.");
            return AssetServerAssetInterop.ReadUtf8(
                handle,
                NativeMethods.acacia_text_asset_text,
                $"Asset '{AssetRef}' has no text payload."
            );
        }
    }

    public AcaciaAwaitable<T> Ready
    {
        get
        {
            EnsureNotDisposed();
            if (IsDone)
                return new AcaciaAwaitable<T>(new CompletedFuncValueContinuation<T>(GetReadyResult));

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
                ? $"Asset '{AssetRef}' finished with state {state}."
                : $"Asset '{AssetRef}' finished with state {state}: {error}"
        );
    }

    private unsafe string? GetNativeError()
    {
        var handle = Handle;
        if (handle == 0)
            return null;

        int len = NativeMethods.acacia_asset_handle_error(handle, IntPtr.Zero, 0);
        if (len == 0)
            return null;
        if (len < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Asset error read failed."));

        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = NativeMethods.acacia_asset_handle_error(handle, (IntPtr)ptr, bytes.Length);
            if (required != bytes.Length)
                throw new InvalidOperationException(NativeErrors.Describe("Asset error buffer contract was violated."));
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    private static unsafe byte[] ReadNativeBytes(ulong handle)
    {
        int len = AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_binary_asset_len(handle),
            "BytesAsset is not loaded."
        );
        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = NativeMethods.acacia_binary_asset_bytes(handle, (IntPtr)ptr, bytes.Length);
            if (required != bytes.Length)
                throw new InvalidOperationException("BytesAsset byte buffer contract was violated.");
        }

        return bytes;
    }

    private void EnsureNotDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(AssetHandle<T>));
    }

    private static bool IsTerminal(AssetState state) =>
        state is AssetState.Loaded or AssetState.Failed or AssetState.Missing;
}
