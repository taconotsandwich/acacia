#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Pass builder for declaring inputs, outputs, shader inputs, and compute dispatches
/// inside <see cref="RenderGraph.AddComputePass"/>.
/// </summary>
public sealed partial class ComputePassBuilder
{
    private readonly RenderGraph.MockPass? _mock;

    internal ComputePassBuilder(RenderGraph.MockPass? mock)
    {
        _mock = mock;
    }

    public void ReadTexture(GraphTextureHandle handle)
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

    public void WriteTexture(GraphTextureHandle handle)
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

    public void ReadBuffer(GraphBufferHandle handle)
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

    public void WriteBuffer(GraphBufferHandle handle)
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
        if (desc.ShaderHandle == 0)
            throw new RenderGraphException(RenderGraphError.InvalidHandle, "Compute shader handle is invalid.");
        if (desc.KernelShader != desc.ShaderHandle)
            throw new RenderGraphException(
                RenderGraphError.ForeignKernel,
                "The kernel belongs to another compute shader."
            );
        if (desc.GroupsX <= 0 || desc.GroupsY <= 0 || desc.GroupsZ <= 0)
            throw new RenderGraphException(
                RenderGraphError.InvalidWorkgroups,
                "Compute dispatch workgroup counts must be positive."
            );
        if (_mock is not null)
        {
            _mock.Record("dispatch", desc);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_dispatch(
                desc.ShaderHandle,
                desc.KernelShader,
                desc.KernelSlot,
                (uint)desc.GroupsX,
                (uint)desc.GroupsY,
                (uint)desc.GroupsZ
            ),
            "Failed to record compute dispatch"
        );
    }
}
