#nullable enable
using System;
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Rendering;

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
    private readonly bool _ownsHandle;
    private readonly int _count;
    private readonly int _stride;
    private readonly int _byteLength;
    private readonly ComputeBufferType _type;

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
            var status = NativeMethods.acacia_compute_buffer_create(
                count, stride, (int)type, (nint)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to create ComputeBuffer", status));
        }
        _handle = handle;
        _ownsHandle = true;
        _count = count;
        _stride = stride;
        _byteLength = byteLength;
        _type = type;
    }

    private ComputeBuffer(ulong handle, int count, int stride, ComputeBufferType type, bool ownsHandle)
    {
        if (handle == 0)
            throw new ArgumentException("ComputeBuffer handle must be non-zero.", nameof(handle));
        if (count <= 0)
            throw new ArgumentException("Count must be positive.", nameof(count));
        if (stride <= 0)
            throw new ArgumentException("Stride must be positive.", nameof(stride));
        EnumGuards.ThrowIfUndefined(type, nameof(type));

        _handle = handle;
        _ownsHandle = ownsHandle;
        _count = count;
        _stride = stride;
        _byteLength = checked(count * stride);
        _type = type;
    }

    internal static ComputeBuffer WrapBorrowed(ulong handle, int count, int stride, ComputeBufferType type = ComputeBufferType.Default) =>
        new(handle, count, stride, type, ownsHandle: false);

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

    /// <summary>Native compute buffer usage type.</summary>
    public ComputeBufferType Type
    {
        get
        {
            ThrowIfDisposed();
            return _type;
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
        ValidateSpanShape<T>(data.Length, nameof(data));
        unsafe
        {
            fixed (T* ptr = data)
            {
                var status = NativeMethods.acacia_compute_buffer_set_data(
                    _handle, (nint)ptr, _byteLength);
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
        ValidateSpanShape<T>(data.Length, nameof(data));
        unsafe
        {
            fixed (T* ptr = data)
            {
                var status = NativeMethods.acacia_compute_buffer_get_data(
                    _handle, (nint)ptr, _byteLength);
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
            if (_ownsHandle && _handle != 0)
            {
                NativeMethods.acacia_compute_buffer_destroy(_handle);
            }
            _handle = 0;
            _disposed = true;
        }
        GC.SuppressFinalize(this);
    }

    ~ComputeBuffer()
    {
        if (!_disposed)
        {
            if (_ownsHandle && _handle != 0)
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

    private void ValidateSpanShape<T>(int elementCount, string paramName) where T : unmanaged
    {
        int elementSize = Unsafe.SizeOf<T>();
        if (elementSize != _stride)
            throw new ArgumentException($"Element size must equal buffer stride {_stride}, got {elementSize}.", paramName);
        if (elementCount != _count)
            throw new ArgumentException($"Span length must equal buffer count {_count}, got {elementCount}.", paramName);
    }
}
