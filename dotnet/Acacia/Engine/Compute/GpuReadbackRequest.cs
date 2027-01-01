#nullable enable
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Rendering;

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

    /// <summary>Whether the readback has finished and its data can be read.</summary>
    public bool Done => Volatile.Read(ref _disposed) == 0 && Poll().Done;

    /// <summary>Why the readback failed, or null when it has not.</summary>
    public ReadbackError? Error => Volatile.Read(ref _disposed) == 0 ? Poll().Error : null;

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
    /// Clear <paramref name="destination"/>, fill it with the readback data, and return how many
    /// elements the data holds in total.
    /// </summary>
    public int GetData<T>(List<T> destination)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(destination);
        int total = RequireDoneElementCount<T>();
        destination.Clear();
        CollectionsMarshal.SetCount(destination, total);
        CopyTo(CollectionsMarshal.AsSpan(destination));
        return total;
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

    private unsafe ReadbackState Poll()
    {
        byte status,
            error;
        ReadbackException.ThrowIfFailed(
            NativeMethods.acacia_readback_poll(_handle, (nint)(&status), (nint)(&error)),
            "failed to poll GPU readback"
        );
        return new ReadbackState(status, error);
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
        Poll().RequireDone("GPU readback");
        return _byteLength / elementSize;
    }

    private unsafe void CopyTo<T>(Span<T> destination)
        where T : unmanaged
    {
        if (destination.IsEmpty)
            return;
        fixed (T* ptr = destination)
        {
            ReadbackException.ThrowIfFailed(
                NativeMethods.acacia_readback_get_data(_handle, (nint)ptr, destination.Length * Unsafe.SizeOf<T>()),
                "failed to read GPU readback data"
            );
        }
    }
}
