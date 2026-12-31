#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Compute;

/// <summary>
/// Non-blocking GPU-to-CPU data readback.
/// </summary>
public static class AsyncGpuReadback
{
    /// <summary>
    /// Request a readback from a compute buffer. The GPU copy runs at the end
    /// of the current frame after compute dispatches and rendering.
    /// </summary>
    public static GpuReadbackRequest Request(ComputeBuffer src)
    {
        ArgumentNullException.ThrowIfNull(src);
        int byteLength = src.ByteLength;
        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_readback_request_buffer(src.Handle, (nint)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to request GPU readback", status));
        }
        return new GpuReadbackRequest(handle, byteLength, ownsHandle: true);
    }

    /// <summary>
    /// Request a readback from a render texture. The GPU copy runs at the end
    /// of the current frame after compute dispatches and rendering.
    /// </summary>
    public static GpuReadbackRequest Request(RuntimeRenderTexture src)
    {
        ArgumentNullException.ThrowIfNull(src);
        ulong rtHandle = src.Handle;
        ulong handle;
        int byteLength;
        unsafe
        {
            var status = NativeMethods.acacia_readback_request_texture(rtHandle, (nint)(&handle), (nint)(&byteLength));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("failed to request GPU texture readback", status)
                );
        }
        return new GpuReadbackRequest(handle, byteLength, ownsHandle: true);
    }
}
