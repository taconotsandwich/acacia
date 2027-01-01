#nullable enable
using System.Runtime.CompilerServices;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Compute;

/// <summary>
/// A GPU storage buffer for use with compute shaders.
/// </summary>
public sealed class ComputeBuffer : IDisposable
{
    private ulong _handle;
    private int _disposed;
    private readonly bool _ownsHandle;
    private readonly int _count;
    private readonly int _stride;
    private readonly int _byteLength;

    /// <summary>
    /// Create a zeroed compute buffer with the given element count and stride. Every buffer can be a
    /// storage buffer of a compute shader and hold the workgroup counts of an indirect dispatch.
    /// </summary>
    /// <param name="count">Number of elements.</param>
    /// <param name="stride">Bytes per element.</param>
    public ComputeBuffer(int count, int stride)
    {
        if (count <= 0)
            throw new ArgumentException("Count must be positive.", nameof(count));
        if (stride <= 0)
            throw new ArgumentException("Stride must be positive.", nameof(stride));
        int byteLength;
        try
        {
            byteLength = checked(count * stride);
        }
        catch (OverflowException)
        {
            throw new ArgumentOutOfRangeException(nameof(count), count, "Count * stride must fit in Int32.");
        }

        ulong handle;
        unsafe
        {
            ComputeBufferException.ThrowIfFailed(
                NativeMethods.acacia_compute_buffer_create(count, stride, (nint)(&handle)),
                "failed to create ComputeBuffer"
            );
        }
        _handle = handle;
        _ownsHandle = true;
        _count = count;
        _stride = stride;
        _byteLength = byteLength;
    }

    private ComputeBuffer(ulong handle, int count, int stride, bool ownsHandle)
    {
        if (handle == 0)
            throw new ArgumentException("ComputeBuffer handle must be non-zero.", nameof(handle));
        if (count <= 0)
            throw new ArgumentException("Count must be positive.", nameof(count));
        if (stride <= 0)
            throw new ArgumentException("Stride must be positive.", nameof(stride));

        _handle = handle;
        _ownsHandle = ownsHandle;
        _count = count;
        _stride = stride;
        _byteLength = checked(count * stride);
    }

    internal static ComputeBuffer WrapBorrowed(ulong handle, int count, int stride) =>
        new(handle, count, stride, ownsHandle: false);

    /// <summary>The native handle (for internal use).</summary>
    internal ulong Handle
    {
        get
        {
            ThrowIfDisposed();
            return _handle;
        }
    }

    /// <summary>Number of elements in the buffer.</summary>
    public int Count
    {
        get
        {
            ThrowIfDisposed();
            return _count;
        }
    }

    /// <summary>Bytes per element.</summary>
    public int Stride
    {
        get
        {
            ThrowIfDisposed();
            return _stride;
        }
    }

    /// <summary>Total buffer size in bytes.</summary>
    public int ByteLength
    {
        get
        {
            ThrowIfDisposed();
            return _byteLength;
        }
    }

    /// <summary>
    /// Upload data from a span of unmanaged values to the buffer.
    /// <c>sizeof(T)</c> must equal <see cref="Stride"/> and the span length must
    /// equal <see cref="Count"/>.
    /// </summary>
    public void SetData<T>(ReadOnlySpan<T> data)
        where T : unmanaged
    {
        ThrowIfDisposed();
        ValidateSpanShape<T>(data.Length, nameof(data));
        unsafe
        {
            fixed (T* ptr = data)
            {
                ComputeBufferException.ThrowIfFailed(
                    NativeMethods.acacia_compute_buffer_set_data(_handle, (nint)ptr, _byteLength),
                    "failed to upload ComputeBuffer data"
                );
            }
        }
    }

    /// <summary>
    /// Download buffer data into a span of unmanaged values, waiting for the GPU. It fails with a
    /// <see cref="ReadbackException"/>, as every readback does.
    /// </summary>
    public void GetData<T>(Span<T> data)
        where T : unmanaged
    {
        ThrowIfDisposed();
        ValidateSpanShape<T>(data.Length, nameof(data));
        unsafe
        {
            fixed (T* ptr = data)
            {
                ReadbackException.ThrowIfFailed(
                    NativeMethods.acacia_compute_buffer_get_data(_handle, (nint)ptr, _byteLength),
                    "failed to download ComputeBuffer data"
                );
            }
        }
    }

    /// <summary>Release the compute buffer resources.</summary>
    public void Dispose()
    {
        ReleaseHandle();
        GC.SuppressFinalize(this);
    }

    ~ComputeBuffer()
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
                NativeMethods.acacia_compute_buffer_destroy(handle);
        }
    }

    private void ThrowIfDisposed()
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(ComputeBuffer));
    }

    private void ValidateSpanShape<T>(int elementCount, string paramName)
        where T : unmanaged
    {
        int elementSize = Unsafe.SizeOf<T>();
        if (elementSize != _stride)
            throw new ArgumentException(
                $"Element size must equal buffer stride {_stride}, got {elementSize}.",
                paramName
            );
        if (elementCount != _count)
            throw new ArgumentException(
                $"Span length must equal buffer count {_count}, got {elementCount}.",
                paramName
            );
    }
}
