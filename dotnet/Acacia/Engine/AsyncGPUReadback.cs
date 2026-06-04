#nullable enable
using System;

namespace Acacia.Engine;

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
        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_readback_request_buffer(
                src.Handle, (nint)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to request GPU readback", status));
        }
        return new GpuReadbackRequest(handle);
    }
}

/// <summary>
/// Represents an in-flight GPU readback request.
/// </summary>
public sealed class GpuReadbackRequest : IDisposable
{
    private ulong _handle;
    private bool _released;

    internal GpuReadbackRequest(ulong handle)
    {
        _handle = handle;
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
        if (!Done)
            throw new InvalidOperationException("Readback is not done yet.");

        unsafe
        {
            int byteLen = dest.Length * sizeof(T);
            fixed (T* ptr = dest)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_readback_get_data(_handle, (nint)ptr, byteLen),
                    "failed to read GPU readback data");
            }
        }
    }

    /// <summary>Release the readback request, freeing its data.</summary>
    public void Release()
    {
        if (!_released)
        {
            NativeMethods.acacia_readback_release(_handle);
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
}
