#nullable enable
using Acacia.Engine.Compute;

namespace Acacia.Engine.Rendering;

public sealed partial class ComputeDispatchDesc
{
    /// <summary>
    /// Run <paramref name="kernel"/> of <paramref name="shader"/> over the given positive numbers of
    /// workgroups.
    /// </summary>
    public ComputeDispatchDesc(ComputeShader shader, ComputeKernel kernel, int groupsX, int groupsY, int groupsZ)
        : this(HandleOf(shader), kernel.Shader, kernel.Slot, groupsX, groupsY, groupsZ) { }

    /// <summary>The kernel to run.</summary>
    public ComputeKernel Kernel => new(KernelShader, KernelSlot);

    private static ulong HandleOf(ComputeShader shader)
    {
        ArgumentNullException.ThrowIfNull(shader);
        return shader.Handle;
    }
}
