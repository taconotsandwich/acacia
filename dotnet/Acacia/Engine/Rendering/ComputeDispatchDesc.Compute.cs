#nullable enable
using Acacia.Engine.Compute;

namespace Acacia.Engine.Rendering;

public sealed partial class ComputeDispatchDesc
{
    public ComputeDispatchDesc(ComputeShader shader, string kernel, uint groupsX, uint groupsY, uint groupsZ)
        : this(shader.Handle, kernel, groupsX, groupsY, groupsZ) { }
}
