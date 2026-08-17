#nullable enable
using System;
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Non-blocking GPU-to-CPU data readback.
/// </summary>
public static class AsyncGPUReadback
{
    /// <summary>
    /// Request a readback from a compute buffer.
    /// </summary>
    public static GpuReadbackRequest Request(ComputeBuffer src)
    {
        ArgumentNullException.ThrowIfNull(src);
        int byteLength = src.ByteLength;
        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_readback_request_buffer(
                src.Handle, (nint)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to request GPU readback", status));
        }
        return new GpuReadbackRequest(handle, byteLength, ownsHandle: true);
    }
}

/// <summary>
/// Represents an in-flight GPU readback request.
/// </summary>
public sealed class GpuReadbackRequest : IDisposable
{
    private ulong _handle;
    private bool _released;
    private readonly bool _ownsHandle;
    private readonly int _byteLength;

    internal GpuReadbackRequest(ulong handle, int byteLength, bool ownsHandle = false)
    {
        if (handle == 0)
            throw new ArgumentException("Readback handle must be non-zero.", nameof(handle));
        if (byteLength < 0)
            throw new ArgumentOutOfRangeException(nameof(byteLength), byteLength, "Readback byte length must be non-negative.");
        _handle = handle;
        _ownsHandle = ownsHandle;
        _byteLength = byteLength;
    }

    /// <summary>Whether the readback has completed successfully.</summary>
    public bool Done
    {
        get
        {
            if (_released) return false;
            return PollStatus() == 1; // ReadbackStatus::Done
        }
    }

    /// <summary>Whether the readback encountered an error.</summary>
    public bool HasError
    {
        get
        {
            if (_released) return false;
            return PollStatus() == 2; // ReadbackStatus::Error
        }
    }

    /// <summary>
    /// Get the readback data as a new array. Caller specifies expected element count.
    /// </summary>
    public T[] GetData<T>(int count) where T : unmanaged
    {
        if (_released)
            throw new ObjectDisposedException(nameof(GpuReadbackRequest));
        if (count < 0)
            throw new ArgumentOutOfRangeException(nameof(count), count, "Readback element count must be non-negative.");
        ValidateSpanShape<T>(count, nameof(count));
        if (!Done)
            throw new InvalidOperationException("Readback is not done yet.");

        T[] result = new T[count];
        GetData<T>(result.AsSpan());
        return result;
    }

    /// <summary>
    /// Get the readback data into a caller-provided span.
    /// </summary>
    public void GetData<T>(Span<T> dest) where T : unmanaged
    {
        if (_released)
            throw new ObjectDisposedException(nameof(GpuReadbackRequest));
        ValidateSpanShape<T>(dest.Length, nameof(dest));
        if (!Done)
            throw new InvalidOperationException("Readback is not done yet.");

        unsafe
        {
            fixed (T* ptr = dest)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_readback_get_data(_handle, (nint)ptr, _byteLength),
                    "failed to read GPU readback data");
            }
        }
    }

    /// <summary>Release the readback request, freeing its data.</summary>
    public void Release()
    {
        if (!_released)
        {
            if (_ownsHandle && _handle != 0)
                NativeMethods.acacia_readback_release(_handle);
            _handle = 0;
            _released = true;
        }
    }

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    ~GpuReadbackRequest()
    {
        Release();
    }

    private unsafe byte PollStatus()
    {
        byte status;
        ThrowIfFailed(
            NativeMethods.acacia_readback_poll(_handle, (nint)(&status)),
            "failed to poll GPU readback");
        return status;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private void ValidateSpanShape<T>(int elementCount, string paramName) where T : unmanaged
    {
        int byteLength;
        try
        {
            byteLength = checked(elementCount * Unsafe.SizeOf<T>());
        }
        catch (OverflowException)
        {
            throw new ArgumentOutOfRangeException(paramName, elementCount, "Readback byte count must fit in Int32.");
        }

        if (byteLength != _byteLength)
            throw new ArgumentException($"Readback destination must be exactly {_byteLength} bytes, got {byteLength}.", paramName);
    }
}
