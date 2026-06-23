namespace Acacia.Engine;

/// <summary>A frame-based 2D sprite animation clip.</summary>
/// <remarks>
/// Authored as an <c>AnimationClip2D</c> <c>.acaciadata</c> asset, then baked by
/// import into a runtime sprite-animation cache referenced by UUID. The clip's
/// frames, durations, and loop mode are resolved by the 2D render feature at
/// draw time; scripts reference a clip through
/// <see cref="AssetRef{AnimationClip2D}"/> and bind it to an entity via
/// <see cref="Animator2D.Play(AssetRef{AnimationClip2D})"/>.
/// </remarks>
[AssetCatalogType("AnimationClip2D")]
public sealed class AnimationClip2D : Asset
{
    private readonly AssetServerAssetState _state;

    internal AnimationClip2D(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
