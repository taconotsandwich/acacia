#nullable enable
using System.Numerics;
using Acacia.Engine.Compute;

namespace Acacia.Engine.Rendering;

/// <remarks>
/// Every <see cref="ComputeInput"/> that a pass sets must be of a shader that the same pass dispatches.
/// </remarks>
public sealed partial class ComputePassBuilder
{
    /// <summary>Set the scalar float <paramref name="input"/> for this pass.</summary>
    public void SetGlobalFloat(ComputeInput input, float value)
    {
        if (_mock is not null)
        {
            _mock.Record("set_global_float", input);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_set_global_float(input.Shader, input.Slot, value),
            "Failed to set compute pass float input"
        );
    }

    /// <summary>Set the vector <paramref name="input"/> for this pass.</summary>
    public void SetGlobalVector(ComputeInput input, Vector4 value)
    {
        if (_mock is not null)
        {
            _mock.Record("set_global_vector", input);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_set_global_vector(
                input.Shader,
                input.Slot,
                value.X,
                value.Y,
                value.Z,
                value.W
            ),
            "Failed to set compute pass vector input"
        );
    }

    /// <summary>Set the matrix <paramref name="input"/> for this pass.</summary>
    public unsafe void SetGlobalMatrix(ComputeInput input, Matrix4x4 value)
    {
        if (_mock is not null)
        {
            _mock.Record("set_global_matrix", input);
            return;
        }
        float* matrix = stackalloc float[16];
        RenderGraph.WriteMatrix(value, new Span<float>(matrix, 16));
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_set_global_matrix(input.Shader, input.Slot, (nint)matrix),
            "Failed to set compute pass matrix input"
        );
    }

    /// <summary>
    /// Bind <paramref name="texture"/> to the sampled texture <paramref name="input"/> for this pass and declare
    /// that the pass reads it.
    /// </summary>
    public void SetGlobalTexture(ComputeInput input, GraphTextureHandle texture)
    {
        if (_mock is not null)
        {
            _mock.Record("set_global_texture", input);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_compute_pass_set_global_texture(input.Shader, input.Slot, texture.Raw),
            "Failed to set compute pass texture input"
        );
    }
}
