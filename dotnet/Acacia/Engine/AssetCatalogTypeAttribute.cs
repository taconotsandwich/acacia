namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Class, Inherited = false)]
public sealed class AssetCatalogTypeAttribute : Attribute
{
    public AssetCatalogTypeAttribute(string key)
    {
        RuntimeReferenceGuards.RequireName(key, nameof(key));
        Key = key;
    }

    public string Key { get; }
}
