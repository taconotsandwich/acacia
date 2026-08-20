#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN3D
namespace Acacia.Engine.Terrain3D;

/// <summary>
/// The baked terrain asset a <see cref="Terrain3D"/> renders and samples.
/// Carries no managed API: it exists so a field can be typed
/// <c>AssetRef&lt;TerrainDataAsset&gt;</c> and the editor's asset picker can
/// filter on the engine type. Distinct from <see cref="TerrainData"/>, which is
/// plain authoring data rather than an asset.
/// </summary>
[AssetCatalogType("acacia.terrain.terraindata")]
public sealed class TerrainDataAsset : Asset;

/// <summary>
/// A terrain tile's baked data. Carries no managed API: it exists so a field
/// can be typed <c>AssetRef&lt;TileDataAsset&gt;</c> and the editor's asset
/// picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.terrain.tiledata")]
public sealed class TileDataAsset : Asset;
#endif
