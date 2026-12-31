#nullable enable
using System.ComponentModel;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Base class for the binding types generated from an imported morph binding
/// descriptor. Each generated subclass exposes one float property per morph
/// target and passes the signature of the target set it was compiled against
/// on every call, so a re-import that changes the target set is rejected
/// rather than silently driving the wrong target.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public abstract class ImportedMorphBinding
{
    private readonly ulong _bindingSignature;

    protected ImportedMorphBinding(SkinnedMeshRenderer renderer, ulong bindingSignature)
    {
        ArgumentNullException.ThrowIfNull(renderer);

        Renderer = renderer;
        _bindingSignature = bindingSignature;
    }

    /// <summary>The renderer whose morph targets this binding drives.</summary>
    public SkinnedMeshRenderer Renderer { get; }

    /// <summary>True once the bound renderer's morph target data has finished loading.</summary>
    public bool IsReady => Renderer.BlendShapes.IsReady;

    /// <summary>Load state of the bound renderer's morph target data.</summary>
    public AssetState State => Renderer.BlendShapes.State;

    /// <summary>
    /// Reads one morph target weight. Before the morph data loads this reads back
    /// the buffered weight, or 0 when nothing has been written yet.
    /// </summary>
    protected float Get(string name)
    {
        byte[] bytes = SkinnedMeshRenderer.EncodeBlendShapeName(name);
        unsafe
        {
            float weight;
            fixed (byte* ptr = bytes)
            {
                SkinnedMeshRenderer.ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_morph_binding_weight(
                        Renderer.Entity,
                        _bindingSignature,
                        (nint)ptr,
                        bytes.Length,
                        (nint)(&weight)
                    )
                );
            }
            return weight;
        }
    }

    /// <summary>
    /// Writes one morph target weight. Writes made before the morph data loads are
    /// buffered and applied once it is available.
    /// </summary>
    protected void Set(string name, float value)
    {
        byte[] bytes = SkinnedMeshRenderer.EncodeBlendShapeName(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                SkinnedMeshRenderer.ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_morph_binding_weight(
                        Renderer.Entity,
                        _bindingSignature,
                        (nint)ptr,
                        bytes.Length,
                        value
                    )
                );
            }
        }
    }
}
