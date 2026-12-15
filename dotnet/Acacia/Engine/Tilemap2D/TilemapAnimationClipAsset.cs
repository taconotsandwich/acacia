#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP
namespace Acacia.Engine.Tilemap2D;

/// <summary>
/// An animated tile's clip. Carries no managed API: it exists so a field can be
/// typed <c>AssetRef&lt;TilemapAnimationClipAsset&gt;</c> and the editor's asset picker
/// can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.tilemap.animationclip")]
public sealed class TilemapAnimationClipAsset : Asset;
#endif
