namespace Acacia.Engine.Rendering3D;

/// <summary>
/// The blend shapes of the skinned mesh on a node: what its morph target asset declares, and the weights
/// scripts set over what animation plays. Reach it through <see cref="SkinnedMeshRenderer.BlendShapes"/>.
/// </summary>
/// <remarks>
/// A weight is a number from 0 (the target is off) to 1 (the whole target). Weights can be set before
/// the morph target asset has loaded: they are kept and applied once it has. Every member but
/// <see cref="IsReady"/> throws a <see cref="BlendShapeException"/> exactly when the engine refuses the
/// call, and its <see cref="BlendShapeException.Error"/> says why.
/// </remarks>
public sealed class BlendShapes
{
    internal BlendShapes(Entity entity)
    {
        Entity = entity;
    }

    /// <summary>The renderer's entity.</summary>
    internal Entity Entity { get; }

    /// <summary>How many blend shapes the mesh has.</summary>
    public int Count
    {
        get
        {
            unsafe
            {
                uint count;
                BlendShapeException.ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_count(Entity, (nint)(&count))
                );
                return checked((int)count);
            }
        }
    }

    /// <summary>
    /// How far the morph target asset has loaded. A renderer whose reference names no asset, or an asset
    /// the engine cannot load, reads as <see cref="AssetState.Missing"/>.
    /// </summary>
    public AssetState State
    {
        get
        {
            BlendShapeException.ThrowIfFailed(ReadState(out AssetState state));
            return state;
        }
    }

    /// <summary>Whether the morph target asset has loaded.</summary>
    public bool IsReady => ReadState(out AssetState state) == StatusCode.Ok && state == AssetState.Loaded;

    /// <summary>The name of the blend shape at <paramref name="index"/>, or null past the last one.</summary>
    public string? Name(int index)
    {
        int required = NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_name(
            Entity,
            unchecked((uint)index),
            nint.Zero,
            0
        );
        if (required == int.MinValue)
            throw BlendShapeException.LastFailure(StatusCode.InternalError);
        if (required == 0)
            return null;

        byte[] bytes = new byte[required < 0 ? checked(-required) : required];
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                int written = NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_name(
                    Entity,
                    unchecked((uint)index),
                    (nint)ptr,
                    bytes.Length
                );
                if (written == int.MinValue)
                    throw BlendShapeException.LastFailure(StatusCode.InternalError);
                if (written != bytes.Length)
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            "Native blend shape name buffer contract was violated",
                            StatusCode.InternalError
                        )
                    );
            }
        }
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    /// <summary>
    /// The index of the blend shape named <paramref name="name"/>, or null when the mesh has none of
    /// that name.
    /// </summary>
    public int? Find(string name)
    {
        byte[] bytes = EncodeName(name);
        unsafe
        {
            int index;
            fixed (byte* ptr = bytes)
            {
                BlendShapeException.ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_find_blend_shape(
                        Entity,
                        (nint)ptr,
                        bytes.Length,
                        (nint)(&index)
                    )
                );
            }
            return index < 0 ? null : index;
        }
    }

    /// <summary>
    /// Set the weight of the blend shape named <paramref name="name"/>, over whatever animation plays
    /// on it. Before the morph target asset has loaded, every name is taken; once it has, a name the
    /// mesh lacks is refused.
    /// </summary>
    public void SetWeight(string name, float weight)
    {
        byte[] bytes = EncodeName(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                BlendShapeException.ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_blend_shape_weight(
                        Entity,
                        (nint)ptr,
                        bytes.Length,
                        weight
                    )
                );
            }
        }
    }

    /// <summary>
    /// The weight scripts set for the blend shape named <paramref name="name"/>: zero for one no script
    /// has set.
    /// </summary>
    public float Weight(string name)
    {
        byte[] bytes = EncodeName(name);
        unsafe
        {
            float weight;
            fixed (byte* ptr = bytes)
            {
                BlendShapeException.ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_weight(
                        Entity,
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
    /// Set the weight of the blend shape at <paramref name="index"/>. The morph target asset must have
    /// loaded, since the index is read from it.
    /// </summary>
    public void SetWeight(int index, float weight)
    {
        BlendShapeException.ThrowIfFailed(
            NativeMethods.acacia_skinned_mesh_renderer_set_blend_shape_weight_index(
                Entity,
                unchecked((uint)index),
                weight
            )
        );
    }

    /// <summary>
    /// The weight scripts set for the blend shape at <paramref name="index"/>. The morph target asset
    /// must have loaded, since the index is read from it.
    /// </summary>
    public float Weight(int index)
    {
        unsafe
        {
            float weight;
            BlendShapeException.ThrowIfFailed(
                NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_weight_index(
                    Entity,
                    unchecked((uint)index),
                    (nint)(&weight)
                )
            );
            return weight;
        }
    }

    /// <summary>Drop every weight scripts set, so animation alone drives the blend shapes.</summary>
    public void ClearWeights()
    {
        BlendShapeException.ThrowIfFailed(NativeMethods.acacia_skinned_mesh_renderer_clear_blend_shape_weights(Entity));
    }

    private unsafe StatusCode ReadState(out AssetState state)
    {
        byte raw;
        StatusCode status = NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_state(Entity, (nint)(&raw));
        state = (AssetState)raw;
        return status;
    }

    private static byte[] EncodeName(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        return RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
    }
}
