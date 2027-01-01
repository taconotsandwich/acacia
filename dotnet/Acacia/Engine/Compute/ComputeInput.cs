#nullable enable

namespace Acacia.Engine.Compute;

/// <summary>
/// An input of a <see cref="ComputeShader"/>, from <see cref="ComputeShader.Input"/>. It works for
/// that shader alone and stays good when the shader reloads.
/// </summary>
public readonly record struct ComputeInput
{
    /// <summary>The native handle of the shader it belongs to.</summary>
    internal ulong Shader { get; }

    /// <summary>Its place among the input names of the shader.</summary>
    internal uint Slot { get; }

    internal ComputeInput(ulong shader, uint slot)
    {
        Shader = shader;
        Slot = slot;
    }
}
