namespace Acacia.Engine;

/// <summary>
/// Base class of the asset types. A project's own asset types derive from <see cref="AcaciaDataAsset"/>.
/// </summary>
public abstract class Asset
{
    private protected Asset() { }

    /// <summary>The stable id of the asset in the catalog.</summary>
    public AssetId Id { get; internal set; }
}
