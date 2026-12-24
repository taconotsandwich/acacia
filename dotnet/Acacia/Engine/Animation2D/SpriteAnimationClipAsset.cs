namespace Acacia.Engine.Animation2D;

/// <summary>A frame-based sprite animation clip.</summary>
/// <remarks>
/// Authored as a <c>SpriteAnimationClip</c> <c>.acaciadata</c> asset, then baked by
/// import into a runtime sprite-animation cache referenced by UUID. The clip's
/// frames, durations, and loop mode are resolved by the sprites feature at
/// draw time; scripts reference a clip through
/// <see cref="AssetRef{SpriteAnimationClipAsset}"/> and bind it to an entity via
/// <c>SpriteAnimator.Play</c>.
/// </remarks>
[AssetCatalogType("acacia.animation2d.spriteanimationclip")]
public sealed class SpriteAnimationClipAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal SpriteAnimationClipAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
