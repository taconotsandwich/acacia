namespace Acacia.Engine;

public readonly record struct AssetLoadError(AssetId Id, string Message);

public sealed class AssetGroupHandle : IDisposable
{
    private ulong _handle;

    internal AssetGroupHandle(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentException("Asset group handle must not be zero.", nameof(handle));
        _handle = handle;
    }

    public bool IsDisposed => _handle == 0;

    public float Progress
    {
        get
        {
            EnsureNotDisposed();
            return NativeMethods.acacia_handle_progress(_handle);
        }
    }

    public int TotalCount
    {
        get
        {
            EnsureNotDisposed();
            return NativeMethods.acacia_group_total_count(_handle);
        }
    }

    public int LoadedCount
    {
        get
        {
            EnsureNotDisposed();
            return NativeMethods.acacia_group_loaded_count(_handle);
        }
    }

    public int FailedCount
    {
        get
        {
            EnsureNotDisposed();
            return NativeMethods.acacia_group_failed_count(_handle);
        }
    }

    public bool IsDone => LoadedCount + FailedCount >= TotalCount;

    public bool HasFailed
    {
        get
        {
            EnsureNotDisposed();
            return NativeMethods.acacia_group_has_failed(_handle) != 0;
        }
    }

    public IReadOnlyList<AssetLoadError> Errors
    {
        get
        {
            EnsureNotDisposed();
            return GetErrors();
        }
    }

    public AcaciaAwaitable<AssetGroupHandle> Ready
    {
        get
        {
            if (IsDone)
                return new AcaciaAwaitable<AssetGroupHandle>(
                    new CompletedFuncValueContinuation<AssetGroupHandle>(GetReadyResult));

            var continuation = new PredicateValueContinuation<AssetGroupHandle>(() => IsDone, GetReadyResult);
            ContinuationScheduler.Add(continuation.CreatePending());
            return new AcaciaAwaitable<AssetGroupHandle>(continuation);
        }
    }

    public void Dispose()
    {
        if (_handle == 0)
            return;

        NativeMethods.acacia_group_dispose(_handle);
        _handle = 0;
    }

    private AssetGroupHandle GetReadyResult()
    {
        EnsureNotDisposed();
        if (!HasFailed)
            return this;

        var errors = GetErrors();
        if (errors.Count == 0)
            throw new InvalidOperationException("Asset group load failed.");

        var details = string.Join(
            Environment.NewLine,
            errors.Select(error => $"{error.Id}: {error.Message}"));
        throw new InvalidOperationException(
            $"Asset group load failed with {errors.Count} error(s):{Environment.NewLine}{details}");
    }

    private unsafe List<AssetLoadError> GetErrors()
    {
        int count = NativeMethods.acacia_group_error_count(_handle);
        var errors = new List<AssetLoadError>(Math.Max(count, 0));
        byte* idBytes = stackalloc byte[16];
        for (int i = 0; i < count; i++)
        {
            var status = NativeMethods.acacia_group_error_id(_handle, i, (IntPtr)idBytes);
            if (status != StatusCode.Ok)
                continue;

            var id = AssetId.From(UuidConvert.FromBigEndian(idBytes));
            errors.Add(new AssetLoadError(id, GetErrorMessage(i)));
        }

        return errors;
    }

    private unsafe string GetErrorMessage(int index)
    {
        int len = NativeMethods.acacia_group_error_message(_handle, index, IntPtr.Zero, 0);
        if (len <= 0)
            return string.Empty;

        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = NativeMethods.acacia_group_error_message(
                _handle,
                index,
                (IntPtr)ptr,
                bytes.Length);
            if (required <= 0)
                return string.Empty;
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    private void EnsureNotDisposed()
    {
        if (_handle == 0)
            throw new ObjectDisposedException(nameof(AssetGroupHandle));
    }
}
