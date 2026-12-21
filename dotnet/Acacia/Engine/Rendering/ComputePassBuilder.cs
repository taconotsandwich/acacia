#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Pass builder for declaring inputs, outputs, shader globals, keywords, and
/// compute dispatches inside <see cref="RenderGraph.AddComputePass"/>.
/// </summary>
public sealed class ComputePassBuilder
{
    private readonly RenderGraph.MockPass? _mock;

    internal ComputePassBuilder(RenderGraph.MockPass? mock)
    {
        _mock = mock;
    }

    public void ReadTexture(RenderTextureHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("read_texture", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_read_texture(handle.Raw),
            "Failed to declare compute texture read"
        );
    }

    public void WriteTexture(RenderTextureHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("write_texture", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_write_texture(handle.Raw),
            "Failed to declare compute texture write"
        );
    }

    public void ReadBuffer(RenderBufferHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("read_buffer", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_read_buffer(handle.Raw),
            "Failed to declare compute buffer read"
        );
    }

    public void WriteBuffer(RenderBufferHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("write_buffer", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_write_buffer(handle.Raw),
            "Failed to declare compute buffer write"
        );
    }

    public void SetGlobalFloat(string name, float value)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_float", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_compute_pass_set_global_float((nint)ptr, bytes.Length, value),
                    "Failed to set compute pass float global"
                );
            }
        }
    }

    public void SetGlobalVector(string name, Vector4 value)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_vector", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_compute_pass_set_global_vector(
                        (nint)ptr,
                        bytes.Length,
                        value.X,
                        value.Y,
                        value.Z,
                        value.W
                    ),
                    "Failed to set compute pass vector global"
                );
            }
        }
    }

    public void SetGlobalMatrix(string name, Matrix4x4 value)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_matrix", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        Span<float> matrix = stackalloc float[16];
        RenderGraph.WriteMatrix(value, matrix);
        unsafe
        {
            fixed (byte* ptr = bytes)
            fixed (float* matPtr = matrix)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_compute_pass_set_global_matrix((nint)ptr, bytes.Length, (nint)matPtr),
                    "Failed to set compute pass matrix global"
                );
            }
        }
    }

    public void SetGlobalTexture(string name, RenderTextureHandle texture)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_texture", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_compute_pass_set_global_texture((nint)ptr, bytes.Length, texture.Raw),
                    "Failed to set compute pass texture global"
                );
            }
        }
    }

    public void SetKeyword(string name, bool enabled)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_keyword", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_compute_pass_set_keyword((nint)ptr, bytes.Length, enabled ? (byte)1 : (byte)0),
                    "Failed to set compute pass keyword"
                );
            }
        }
    }

    public void AllowPassCulling(bool allow)
    {
        if (_mock is not null)
        {
            _mock.Record("allow_pass_culling", allow);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_allow_pass_culling(allow ? (byte)1 : (byte)0),
            "Failed to configure compute pass culling"
        );
    }

    public void Dispatch(ComputeDispatchDesc desc)
    {
        ArgumentNullException.ThrowIfNull(desc);
        if (_mock is not null)
        {
            if (desc.Shader == 0)
                throw new RenderGraphException(RenderGraphError.InvalidHandle, "Compute shader handle is invalid.");
            if (string.IsNullOrWhiteSpace(desc.Kernel))
                throw new RenderGraphException(RenderGraphError.InvalidKernelName, "Compute kernel name is empty.");
            if (desc.GroupsX == 0 || desc.GroupsY == 0 || desc.GroupsZ == 0)
                throw new RenderGraphException(
                    RenderGraphError.InvalidWorkgroups,
                    "Compute dispatch workgroup counts must be positive."
                );
            _mock.Record("dispatch", desc);
            return;
        }
        byte[] kernelBytes = System.Text.Encoding.UTF8.GetBytes(desc.Kernel);
        unsafe
        {
            fixed (byte* kernelPtr = kernelBytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_compute_pass_dispatch(
                        desc.Shader,
                        (nint)kernelPtr,
                        kernelBytes.Length,
                        desc.GroupsX,
                        desc.GroupsY,
                        desc.GroupsZ
                    ),
                    "Failed to record compute dispatch"
                );
            }
        }
    }
}
