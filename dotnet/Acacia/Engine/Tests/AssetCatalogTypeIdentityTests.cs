using System.Reflection;
using System.Text.RegularExpressions;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// An asset wrapper's catalog id is written twice on the managed side: once as
/// the <see cref="AssetCatalogTypeAttribute"/> key, which
/// the source generator writes as the editor's AssetRef picker filter, and
/// once as the name <see cref="Assets"/> registers the wrapper under, which is
/// the string the engine compares a loaded asset's catalog type against. The two
/// live in different files, so nothing but this test stops one from being
/// re-keyed while the other keeps the old id - which leaves typed AssetRef
/// fields filtering on an id no asset carries.
/// </summary>
public class AssetCatalogTypeIdentityTests
{
    /// <summary>
    /// The shape the Rust <c>TYPE_NAME</c> rule produces: <c>acacia</c>, the
    /// crate, and the type, each lowercase-alphanumeric.
    /// </summary>
    private static readonly Regex CatalogId =
        new("^acacia\\.[a-z0-9]+\\.[a-z0-9]+$", RegexOptions.CultureInvariant);

    /// <summary>
    /// <c>MaterialAsset</c> stands for the material concept rather than one
    /// engine type, so it is keyed on the name the engine matches against every
    /// concrete material catalog id instead of on a catalog id of its own.
    /// </summary>
    private const string MaterialConceptKey = "Material";

    private static readonly MethodInfo CatalogTypeNameAccessor =
        typeof(Assets).GetMethod(
            nameof(Assets.AssetServerCatalogTypeName),
            BindingFlags.Static | BindingFlags.NonPublic)!;

    private static string? RegisteredCatalogTypeName(Type assetType) =>
        (string?)CatalogTypeNameAccessor.MakeGenericMethod(assetType).Invoke(null, null);

    private static IEnumerable<Type> ConcreteAssetTypes() => typeof(Asset).Assembly
        .GetTypes()
        .Where(type => type.IsClass
            && !type.IsAbstract
            && !type.ContainsGenericParameters
            && typeof(Asset).IsAssignableFrom(type))
        .OrderBy(type => type.FullName, StringComparer.Ordinal);

    private static List<Type> RegisteredAssetWrappers() => ConcreteAssetTypes()
        .Where(type => RegisteredCatalogTypeName(type) is not null)
        .ToList();

    /// <summary>
    /// Every concrete asset class that stands for an engine asset type.
    /// <see cref="AcaciaData"/> subclasses are the other kind of managed asset
    /// and are not in this set: <c>Assets.RegisterDataAssetType</c> keys a data
    /// asset on its own type name, and the source generator falls back to that
    /// same name when no attribute is present, so a data asset is already
    /// identified without an engine catalog id.
    /// </summary>
    private static List<Type> CatalogAssetWrappers() => ConcreteAssetTypes()
        .Where(type => !typeof(AcaciaData).IsAssignableFrom(type))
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
                + System.Environment.NewLine
                + string.Join(System.Environment.NewLine, mismatches));
    }

    /// <summary>
    /// A load asks the engine whether the asset's catalog type is the one its
    /// wrapper registered, and the engine answers only for an id on its list of
    /// the types the managed side may ask for (<c>REQUESTED_TYPE_NAMES</c> in
    /// crates/acacia-scripting-ffi/src/ffi/asset/catalog.rs). Any other id is an
    /// unknown request, so a wrapper registered under an unlisted id can never
    /// load, as AudioSourceGraphAsset could not. The engine refuses an unknown
    /// request before it reads the asset id, so asking with no asset tells the
    /// two answers apart without a catalog.
    /// </summary>
    [Fact]
    public void RegisteredCatalogIds_AreRequestsTheEngineAccepts()
    {
        if (!NativeFfiFixture.IsAvailable("asset-type-requests", "acacia_asset_type_compatible_ref"))
            return;

        // The answer this test looks for is the engine's answer to an unknown
        // request; without that control it could pass on any other failure.
        Assert.Equal(UnknownRequest, RequestWithoutAsset("NotAnAssetType"));

        List<string> unknown = RegisteredAssetWrappers()
            .Select(wrapper => RegisteredCatalogTypeName(wrapper)!)
            .Distinct(StringComparer.Ordinal)
            .Where(id => RequestWithoutAsset(id) == UnknownRequest)
            .Order(StringComparer.Ordinal)
            .ToList();

        Assert.True(
            unknown.Count == 0,
            "Assets registers wrappers under catalog ids the engine does not accept as requests; "
                + "add them to REQUESTED_TYPE_NAMES:"
                + System.Environment.NewLine
                + string.Join(System.Environment.NewLine, unknown));
    }

    /// <summary>What <c>acacia_asset_type_compatible_ref</c> answers an unknown request.</summary>
    private const int UnknownRequest = -1;

    private static unsafe int RequestWithoutAsset(string requestedType)
    {
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(requestedType);
        fixed (byte* type = bytes)
            return NativeMethods.acacia_asset_type_compatible_ref(IntPtr.Zero, (IntPtr)type, bytes.Length);
    }

    /// <summary>
    /// A marker wrapper - one with no members, no loader and no
    /// <c>Assets</c> registration - exists only so a field can be typed
    /// <c>AssetRef&lt;T&gt;</c> and the picker can filter on the engine type,
    /// so its attribute key is the only thing that identifies it. The test
    /// above compares a key against a registration; these have none to compare
    /// against, so the id itself is checked for the shape the Rust
    /// <c>TYPE_NAME</c> rule produces.
    /// </summary>
    [Fact]
    public void AssetWrappers_CarryACatalogIdInTheEngineShape()
    {
        List<Type> wrappers = CatalogAssetWrappers();

        // Guards against a vacuous pass the same way the test above does.
        Assert.NotEmpty(wrappers);

        var offenders = new List<string>();
        foreach (Type wrapper in wrappers)
        {
            string? key = wrapper
                .GetCustomAttribute<AssetCatalogTypeAttribute>(inherit: false)
                ?.Key;
            if (key is null)
            {
                offenders.Add($"{wrapper.FullName}: [AssetCatalogType] is absent.");
                continue;
            }

            if (key != MaterialConceptKey && !CatalogId.IsMatch(key))
            {
                offenders.Add(
                    $"{wrapper.FullName}: [AssetCatalogType] key is '{key}', which is "
                        + $"neither '{MaterialConceptKey}' nor a catalog id of the form "
                        + "acacia.<crate>.<type>.");
            }
        }

        Assert.True(
            offenders.Count == 0,
            "Asset wrappers must carry the engine catalog id of the type they stand for:"
                + System.Environment.NewLine
                + string.Join(System.Environment.NewLine, offenders));
    }
}
