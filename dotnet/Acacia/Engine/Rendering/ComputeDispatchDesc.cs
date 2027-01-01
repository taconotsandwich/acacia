#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for dispatching a compute shader kernel inside a compute pass.</summary>
public sealed partial class ComputeDispatchDesc
{
    /// <summary>The native handle of the shader to run.</summary>
    internal ulong ShaderHandle { get; }

    /// <summary>The native handle of the shader the kernel belongs to.</summary>
    internal ulong KernelShader { get; }

    /// <summary>The kernel's place among the kernel names of its shader.</summary>
    internal uint KernelSlot { get; }

    /// <summary>The number of workgroups along X.</summary>
    public int GroupsX { get; init; }

    /// <summary>The number of workgroups along Y.</summary>
    public int GroupsY { get; init; }

    /// <summary>The number of workgroups along Z.</summary>
    public int GroupsZ { get; init; }

    internal ComputeDispatchDesc(
        ulong shaderHandle,
        ulong kernelShader,
        uint kernelSlot,
        int groupsX,
        int groupsY,
        int groupsZ
    )
    {
        ShaderHandle = shaderHandle;
        KernelShader = kernelShader;
        KernelSlot = kernelSlot;
        GroupsX = groupsX;
        GroupsY = groupsY;
        GroupsZ = groupsZ;
    }
}
