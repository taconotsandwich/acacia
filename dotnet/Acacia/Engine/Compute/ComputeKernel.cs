#nullable enable

namespace Acacia.Engine.Compute;

/// <summary>
/// A kernel of a <see cref="ComputeShader"/>, from <see cref="ComputeShader.Kernel"/>. It works for
/// that shader alone and stays good when the shader reloads.
/// </summary>
public readonly record struct ComputeKernel
{
    /// <summary>The native handle of the shader it belongs to.</summary>
    internal ulong Shader { get; }

    /// <summary>Its place among the kernel names of the shader.</summary>
    internal uint Slot { get; }

    internal ComputeKernel(ulong shader, uint slot)
    {
        Shader = shader;
        Slot = slot;
    }
}
