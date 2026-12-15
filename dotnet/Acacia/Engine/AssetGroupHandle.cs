using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public readonly record struct AssetLoadError
{
    public AssetLoadError(AssetId id, string message)
    {
        RuntimeReferenceGuards.RequireAssetId(id, nameof(id));
        RuntimeReferenceGuards.RequireName(message, nameof(message));
        Id = id;
        Message = message;
    }

    public AssetId Id { get; }

    public string Message { get; }
}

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
            return AssetRuntimeGuards.RequireProgress(
                NativeMethods.acacia_asset_handle_progress(_handle),
                "asset group progress");
        }
    }

    public int TotalCount
    {
        get
        {
            EnsureNotDisposed();
            return AssetRuntimeGuards.RequireCount(
                NativeMethods.acacia_asset_group_total_count(_handle),
                "asset group total count");
        }
    }

    public int LoadedCount
    {
        get
        {
            EnsureNotDisposed();
            return AssetRuntimeGuards.RequireCount(
                NativeMethods.acacia_asset_group_loaded_count(_handle),
                "asset group loaded count");
        }
    }

    public int FailedCount
    {
        get
        {
            EnsureNotDisposed();
            return AssetRuntimeGuards.RequireCount(
                NativeMethods.acacia_asset_group_failed_count(_handle),
                "asset group failed count");
        }
    }

    public bool IsDone
    {
        get
        {
            int total = TotalCount;
            int completed = checked(LoadedCount + FailedCount);
            if (completed > total)
                throw new InvalidOperationException("Asset group completed count cannot exceed total count.");
            return completed >= total;
        }
    }

    public bool HasFailed
    {
        get
        {
            EnsureNotDisposed();
            return AssetRuntimeGuards.RequireBool(
                NativeMethods.acacia_asset_group_has_failed(_handle),
                "asset group failure flag") != 0;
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

        NativeMethods.acacia_asset_group_dispose(_handle);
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
            System.Environment.NewLine,
            errors.Select(error => $"{error.Id}: {error.Message}"));
        throw new InvalidOperationException(
            $"Asset group load failed with {errors.Count} error(s):{System.Environment.NewLine}{details}");
    }

    private unsafe List<AssetLoadError> GetErrors()
    {
        int count = NativeMethods.acacia_asset_group_error_count(_handle);
        count = AssetRuntimeGuards.RequireCount(count, "asset group error count");
        var errors = new List<AssetLoadError>(count);
        byte* idBytes = stackalloc byte[16];
        for (int i = 0; i < count; i++)
        {
            var status = NativeMethods.acacia_asset_group_error_id(_handle, i, (IntPtr)idBytes);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset group error id read failed at {i}", status));

            var id = AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)));
            errors.Add(new AssetLoadError(id, GetErrorMessage(i)));
        }

        return errors;
    }

    private unsafe string GetErrorMessage(int index)
    {
        int len = NativeMethods.acacia_asset_group_error_message(_handle, index, IntPtr.Zero, 0);
        if (len < 0)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Asset group error message read failed at {index}."));
        if (len == 0)
            throw new InvalidOperationException($"Asset group error message at {index} must not be empty.");

        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = NativeMethods.acacia_asset_group_error_message(
                _handle,
                index,
                (IntPtr)ptr,
                bytes.Length);
            if (required != bytes.Length)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset group error message buffer contract was violated at {index}."));
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    private void EnsureNotDisposed()
    {
        if (_handle == 0)
            throw new ObjectDisposedException(nameof(AssetGroupHandle));
    }
}
