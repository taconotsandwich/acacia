using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// An asset wrapper's catalog id is written twice on the managed side: once as
/// the <see cref="AssetCatalogTypeAttribute"/> key, which
/// <c>ComponentDiscovery</c> turns into the editor's AssetRef picker filter, and
/// once as the name <see cref="Assets"/> registers the wrapper under, which is
/// the string the engine compares a loaded asset's catalog type against. The two
/// live in different files, so nothing but this test stops one from being
/// re-keyed while the other keeps the old id - which leaves typed AssetRef
/// fields filtering on an id no asset carries.
/// </summary>
public class AssetCatalogTypeIdentityTests
{
    private static readonly MethodInfo CatalogTypeNameAccessor =
        typeof(Assets).GetMethod(
            nameof(Assets.AssetServerCatalogTypeName),
            BindingFlags.Static | BindingFlags.NonPublic)!;

    private static string? RegisteredCatalogTypeName(Type assetType) =>
        (string?)CatalogTypeNameAccessor.MakeGenericMethod(assetType).Invoke(null, null);

    private static List<Type> RegisteredAssetWrappers() => typeof(Asset).Assembly
        .GetTypes()
        .Where(type => type.IsClass
            && !type.IsAbstract
            && !type.ContainsGenericParameters
            && typeof(Asset).IsAssignableFrom(type))
        .Where(type => RegisteredCatalogTypeName(type) is not null)
        .OrderBy(type => type.FullName, StringComparer.Ordinal)
        .ToList();

    [Fact]
    public void RegisteredAssetWrappers_CarryTheRegisteredCatalogIdAsTheirAttributeKey()
    {
        List<Type> wrappers = RegisteredAssetWrappers();

        // Guards against a vacuous pass: the walk must actually reach the
        // wrappers Assets registers, not silently find none.
        Assert.NotEmpty(wrappers);

        var mismatches = new List<string>();
        foreach (Type wrapper in wrappers)
        {
            string registered = RegisteredCatalogTypeName(wrapper)!;
            string? key = wrapper
                .GetCustomAttribute<AssetCatalogTypeAttribute>(inherit: false)
                ?.Key;
            if (key != registered)
            {
                string carried = key is null ? "is absent" : $"key is '{key}'";
                mismatches.Add(
                    $"{wrapper.FullName}: [AssetCatalogType] {carried} " +
                    $"but Assets registers '{registered}'.");
            }
        }

        Assert.True(
            mismatches.Count == 0,
            "Asset catalog ids disagree between the attribute and the registration:"
                + Environment.NewLine
                + string.Join(Environment.NewLine, mismatches));
    }
}
