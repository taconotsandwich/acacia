namespace Acacia.Engine;

/// <summary>
/// Base class for pure data assets.
/// Subclasses define public fields that are deserialized from .acaciadata TOML files.
/// </summary>
[AssetCatalogType("acacia.asset.data")]
public abstract class AcaciaDataAsset : Asset { }
