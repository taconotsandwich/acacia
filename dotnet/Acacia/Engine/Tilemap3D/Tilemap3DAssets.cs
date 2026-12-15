#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
namespace Acacia.Engine.Tilemap3D;

/// <summary>
/// The tileset a <see cref="Tilemap3D"/> draws from. Carries no managed API: it
/// exists so a field can be typed <c>AssetRef&lt;Tileset3DAsset&gt;</c> and the
/// editor's asset picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.tilemap.tileset3d")]
public sealed class Tileset3DAsset : Asset;

/// <summary>
/// A <see cref="Tilemap3D"/>'s authored cells, the bytes
/// <see cref="TileData3D"/> decodes and encodes. Carries no managed API: it
/// exists so a field can be typed <c>AssetRef&lt;TileData3DAsset&gt;</c> and
/// the editor's asset picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.tilemap.tiledata3d")]
public sealed class TileData3DAsset : Asset;
#endif
