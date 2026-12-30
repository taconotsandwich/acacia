#nullable enable
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Compute;

/// <summary>
/// Represents an in-flight GPU readback request. Dispose it to free the request and its data.
/// </summary>
public sealed class GpuReadbackRequest : IDisposable
{
    private ulong _handle;
    private int _disposed;
    private readonly bool _ownsHandle;
    private readonly int _byteLength;

    internal GpuReadbackRequest(ulong handle, int byteLength, bool ownsHandle = false)
    {
        if (handle == 0)
            throw new ArgumentException("Readback handle must be non-zero.", nameof(handle));
        if (byteLength < 0)
            throw new ArgumentOutOfRangeException(
                nameof(byteLength),
                byteLength,
                "Readback byte length must be non-negative."
            );
        _handle = handle;
        _ownsHandle = ownsHandle;
        _byteLength = byteLength;
    }

    /// <summary>Whether the readback has completed successfully.</summary>
    public bool Done
    {
        get
        {
            if (Volatile.Read(ref _disposed) != 0)
                return false;
            return PollStatus() == 1; // ReadbackStatus::Done
        }
    }

    /// <summary>Whether the readback encountered an error.</summary>
    public bool HasError
    {
        get
        {
            if (Volatile.Read(ref _disposed) != 0)
                return false;
            return PollStatus() == 2; // ReadbackStatus::Error
        }
    }

    /// <summary>
    /// Copy the readback data into <paramref name="destination"/>, as many elements as fit, and
    /// return how many elements the data holds in total.
    /// </summary>
    public int GetData<T>(Span<T> destination)
        where T : unmanaged
    {
        int total = RequireDoneElementCount<T>();
        CopyTo(destination[..Math.Min(destination.Length, total)]);
        return total;
    }

    /// <summary>
    /// Clear <paramref name="destination"/> and fill it with the readback data.
    /// </summary>
    public void GetData<T>(List<T> destination)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(destination);
        int total = RequireDoneElementCount<T>();
        destination.Clear();
        CollectionsMarshal.SetCount(destination, total);
        CopyTo(CollectionsMarshal.AsSpan(destination));
    }

    /// <summary>Free the readback request and its data.</summary>
    public void Dispose()
    {
        ReleaseHandle();
        GC.SuppressFinalize(this);
    }

    ~GpuReadbackRequest()
    {
        try
        {
            ReleaseHandle();
        }
        catch { }
    }

    private void ReleaseHandle()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
        {
            ulong handle = _handle;
            _handle = 0;
            if (_ownsHandle && handle != 0)
                NativeMethods.acacia_readback_release(handle);
        }
    }

    private unsafe byte PollStatus()
    {
        byte status;
        ThrowIfFailed(NativeMethods.acacia_readback_poll(_handle, (nint)(&status)), "failed to poll GPU readback");
        return status;
    }

    /// <summary>
    /// The number of <typeparamref name="T"/> elements the data holds, once the readback is done.
    /// </summary>
    private int RequireDoneElementCount<T>()
        where T : unmanaged
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(GpuReadbackRequest));
        int elementSize = Unsafe.SizeOf<T>();
        if (_byteLength % elementSize != 0)
            throw new ArgumentException(
                $"Readback data of {_byteLength} bytes does not hold whole {elementSize}-byte elements.",
                nameof(T)
            );
        if (!Done)
            throw new InvalidOperationException("Readback is not done yet.");
        return _byteLength / elementSize;
    }

    private unsafe void CopyTo<T>(Span<T> destination)
        where T : unmanaged
    {
        if (destination.IsEmpty)
            return;
        fixed (T* ptr = destination)
        {
            ThrowIfFailed(
                NativeMethods.acacia_readback_get_data(_handle, (nint)ptr, destination.Length * Unsafe.SizeOf<T>()),
                "failed to read GPU readback data"
            );
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
