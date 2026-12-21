#nullable enable
using Acacia.Engine.Compute;

namespace Acacia.Engine.Rendering;

public sealed partial class RenderGraph
{
    public RenderBufferHandle ImportBuffer(string name, ComputeBuffer buffer) => ImportBuffer(name, buffer.Handle);
}
