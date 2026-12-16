using System.Runtime.InteropServices;

namespace Acacia.Engine.Collections;

internal sealed class NativeCollectionHandle : SafeHandle
{
    private readonly Action<ulong>? _release;

    internal NativeCollectionHandle(ulong handle, Action<ulong>? release)
        : base(IntPtr.Zero, release is not null)
    {
        if (handle == 0)
            throw new ArgumentException("Handle must not be zero.", nameof(handle));
        SetHandle(unchecked((nint)handle));
        _release = release;
    }

    public override bool IsInvalid => handle == IntPtr.Zero;

    protected override bool ReleaseHandle()
    {
        _release?.Invoke(unchecked((ulong)(nint)handle));
        return true;
    }

    internal void ThrowIfDisposed(string ownerType)
    {
        if (IsClosed || IsInvalid)
            throw new ObjectDisposedException(ownerType);
    }

    internal ulong Acquire(string ownerType, out bool retained)
    {
        ThrowIfDisposed(ownerType);
        retained = false;
        try
        {
            DangerousAddRef(ref retained);
            return unchecked((ulong)(nint)DangerousGetHandle());
        }
        catch (ObjectDisposedException)
        {
            throw new ObjectDisposedException(ownerType);
        }
    }

    internal TResult WithHandle<TResult>(string ownerType, Func<ulong, TResult> action)
    {
        ulong raw = Acquire(ownerType, out bool retained);
        try
        {
            return action(raw);
        }
        finally
        {
            if (retained)
                DangerousRelease();
        }
    }

    internal void WithHandle(string ownerType, Action<ulong> action)
    {
        ulong raw = Acquire(ownerType, out bool retained);
        try
        {
            action(raw);
        }
        finally
        {
            if (retained)
                DangerousRelease();
        }
    }
}
