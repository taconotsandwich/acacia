
namespace Acacia.Engine;

internal sealed class AssetHandleState : IDisposable
{
    private int _disposed;
    private readonly Func<ulong, StatusCode> _release;

    internal AssetHandleState(ulong handle, Func<ulong, StatusCode>? release = null)
    {
        if (handle == 0)
            throw new ArgumentException("Asset handle must not be zero.", nameof(handle));
        Handle = handle;
        _release = release ?? NativeMethods.acacia_asset_handle_release;
    }

    internal ulong Handle { get; }

    internal bool IsDisposed => Volatile.Read(ref _disposed) != 0;

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0 && Handle != 0)
            _release(Handle);
    }
}
