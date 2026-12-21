#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Usage bitmask for a transient <see cref="RenderGraph"/> buffer.</summary>
[Flags]
public enum GraphBufferUsage : uint
{
    None = 0,
    Storage = 1u << 0,
    Uniform = 1u << 1,
    Vertex = 1u << 2,
    Index = 1u << 3,
    Indirect = 1u << 4,
    CopySrc = 1u << 5,
    CopyDst = 1u << 6,
    All = Storage | Uniform | Vertex | Index | Indirect | CopySrc | CopyDst,
}
