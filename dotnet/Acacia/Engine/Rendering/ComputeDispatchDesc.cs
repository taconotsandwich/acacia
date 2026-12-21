#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for dispatching a compute shader kernel inside a compute pass.</summary>
public sealed partial class ComputeDispatchDesc
{
    public ComputeDispatchDesc(ulong shader, string kernel, uint groupsX, uint groupsY, uint groupsZ)
    {
        ArgumentNullException.ThrowIfNull(kernel);
        Shader = shader;
        Kernel = kernel;
        GroupsX = groupsX;
        GroupsY = groupsY;
        GroupsZ = groupsZ;
    }

    public ulong Shader { get; }

    public string Kernel { get; }

    public uint GroupsX { get; init; }

    public uint GroupsY { get; init; }

    public uint GroupsZ { get; init; }
}
