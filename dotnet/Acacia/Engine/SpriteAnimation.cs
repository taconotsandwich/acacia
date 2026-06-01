namespace Acacia.Engine;

/// <summary>A frame-based sprite-sheet animation clip.</summary>
/// <remarks>
/// Backed by the runtime <c>acacia_sprite::sprite_asset::SpriteAnimation</c>
/// asset (one clip per <c>.sprite-anim</c> file, referenced by UUID). The
/// clip's frames, durations, and loop mode are resolved by the 2D render
/// feature at draw time; scripts reference a clip through
/// <see cref="AssetRef{SpriteAnimation}"/> and bind it to an entity via
/// <see cref="AnimatedSpritePlayer2D.Play"/>.
/// </remarks>
public sealed class SpriteAnimation : Asset
{
    private readonly AssetServerAssetState _state;

    internal SpriteAnimation(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
