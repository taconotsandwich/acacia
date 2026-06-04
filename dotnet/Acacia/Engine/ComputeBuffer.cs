#nullable enable
using System;

namespace Acacia.Engine;

/// <summary>
/// Type of compute buffer, controlling GPU usage flags.
/// </summary>
public enum ComputeBufferType
{
    /// <summary>Read/write structured storage buffer.</summary>
    Default = 0,
    /// <summary>Buffer for indirect dispatch/draw arguments.</summary>
    IndirectArguments = 1,
    /// <summary>Byte-addressable raw buffer.</summary>
    Raw = 2,
}

/// <summary>
/// A GPU storage buffer for use with compute shaders.
/// </summary>
public sealed class ComputeBuffer : IDisposable
{
    private ulong _handle;
    private bool _disposed;

    /// <summary>
    /// Create a new compute buffer with the given element count, stride, and type.
    /// </summary>
    /// <param name="count">Number of elements.</param>
    /// <param name="stride">Bytes per element.</param>
    /// <param name="type">Buffer type (default: Default).</param>
    public ComputeBuffer(int count, int stride, ComputeBufferType type = ComputeBufferType.Default)
    {
        if (count <= 0)
            throw new ArgumentException("Count must be positive.", nameof(count));
        if (stride <= 0)
            throw new ArgumentException("Stride must be positive.", nameof(stride));
        EnumGuards.ThrowIfUndefined(type, nameof(type));

        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_compute_buffer_create(
                count, stride, (int)type, (nint)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to create ComputeBuffer", status));
        }
        _handle = handle;
    }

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
            int count;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_buffer_get_count(_handle, (nint)(&count)),
                    "failed to read ComputeBuffer count");
            }
            return count;
        }
    }

    /// <summary>Bytes per element.</summary>
    public int Stride
    {
        get
        {
            ThrowIfDisposed();
            int stride;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_buffer_get_stride(_handle, (nint)(&stride)),
                    "failed to read ComputeBuffer stride");
            }
            return stride;
        }
    }

    /// <summary>
    /// Upload data from a span of unmanaged values to the buffer.
    /// <c>sizeof(T)</c> must equal <see cref="Stride"/> and the span length must
    /// equal <see cref="Count"/>.
    /// </summary>
    public void SetData<T>(ReadOnlySpan<T> data) where T : unmanaged
    {
        ThrowIfDisposed();
        unsafe
        {
            int byteLen = data.Length * sizeof(T);
            fixed (T* ptr = data)
            {
                var status = NativeMethods.acacia_compute_buffer_set_data(
                    _handle, (nint)ptr, byteLen);
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("failed to upload ComputeBuffer data", status));
            }
        }
    }

    /// <summary>
    /// Download buffer data into a span of unmanaged values (synchronous, CPU stall).
    /// </summary>
    public void GetData<T>(Span<T> data) where T : unmanaged
    {
        ThrowIfDisposed();
        unsafe
        {
            int byteLen = data.Length * sizeof(T);
            fixed (T* ptr = data)
            {
                var status = NativeMethods.acacia_compute_buffer_get_data(
                    _handle, (nint)ptr, byteLen);
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("failed to download ComputeBuffer data", status));
            }
        }
    }

    /// <summary>Release the compute buffer resources.</summary>
    public void Dispose()
    {
        if (!_disposed)
        {
            if (_handle != 0)
            {
                NativeMethods.acacia_compute_buffer_destroy(_handle);
                _handle = 0;
            }
            _disposed = true;
        }
        GC.SuppressFinalize(this);
    }

    ~ComputeBuffer()
    {
        if (!_disposed)
        {
            if (_handle != 0)
                NativeMethods.acacia_compute_buffer_destroy(_handle);
            _disposed = true;
        }
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(ComputeBuffer));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
