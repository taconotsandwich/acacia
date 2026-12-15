#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP
namespace Acacia.Engine.Tilemap2D;

/// <summary>
/// A tilemap tile's baked data. Carries no managed API: it exists so a field
/// can be typed <c>AssetRef&lt;TileData2DAsset&gt;</c> and the editor's asset
/// picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.tilemap.tiledata")]
public sealed class TileData2DAsset : Asset;
#endif
