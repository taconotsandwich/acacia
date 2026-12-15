namespace Acacia.Engine;

internal sealed class AssetServerAssetRegistration<T>
    where T : Asset
{
    internal AssetServerAssetRegistration(string catalogTypeName, Func<AssetId, ulong, T> factory)
    {
        CatalogTypeName = catalogTypeName;
        Factory = factory;
    }

    internal string CatalogTypeName { get; }
    internal Func<AssetId, ulong, T> Factory { get; }
}
