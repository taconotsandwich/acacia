using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>Catalog asset keys.</summary>
    internal static class DescriptorKeys
    {
        /// <summary>
        /// The catalog key of an asset type: its <c>[AssetCatalogType(key)]</c> argument,
        /// or the type's simple name.
        /// </summary>
        internal static string AssetKey(INamedTypeSymbol assetType)
        {
            foreach (AttributeData attr in assetType.GetAttributes())
            {
                if (!GeneratorTypes.IsExactEngineType(attr.AttributeClass, "AssetCatalogTypeAttribute"))
                {
                    continue;
                }
                if (attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is string key)
                {
                    return key;
                }
            }

            return assetType.Name;
        }
    }
}
