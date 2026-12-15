#nullable enable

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
