#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN3D
namespace Acacia.Engine.Terrain3D;

/// <summary>
/// A terrain tile's baked data. Carries no managed API: it exists so a field
/// can be typed <c>AssetRef&lt;TerrainTileDataAsset&gt;</c> and the editor's asset
/// picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.terrain.tiledata")]
public sealed class TerrainTileDataAsset : Asset;
#endif
