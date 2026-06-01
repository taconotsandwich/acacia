namespace Acacia.Engine;

/// <summary>A frame-based 2D sprite animation clip.</summary>
/// <remarks>
/// Backed by one <c>.sprite-anim</c> file, referenced by UUID. The clip's
/// frames, durations, and loop mode are resolved by the 2D render feature at
/// draw time; scripts reference a clip through
/// <see cref="AssetRef{AnimationClip2D}"/> and bind it to an entity via
/// <see cref="Animator2D.Play(AssetRef{AnimationClip2D})"/>.
/// </remarks>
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
