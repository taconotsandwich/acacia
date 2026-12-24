using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public class AssetCatalogTypeIdentityTests
{
    private static readonly Regex CatalogId = new("^acacia\\.[a-z0-9]+\\.[a-z0-9]+$", RegexOptions.CultureInvariant);

    private static readonly MethodInfo CatalogTypeNameAccessor = typeof(Assets).GetMethod(
        nameof(Assets.CatalogTypeName),
        BindingFlags.Static | BindingFlags.NonPublic
    )!;

    private static IEnumerable<(Type Wrapper, string Key)> AnnotatedTypes()
    {
        Assembly[] assemblies = [typeof(Asset).Assembly, typeof(global::Acacia.Editor.Assets.EditorAssets).Assembly];
        foreach (
            Type type in assemblies
                .SelectMany(assembly => assembly.GetTypes())
                .OrderBy(type => type.FullName, StringComparer.Ordinal)
        )
        {
            if (type.GetCustomAttribute<AssetCatalogTypeAttribute>(inherit: false) is { } attribute)
                yield return (type, attribute.Key);
        }
    }

    [Fact]
    public void CatalogAnnotationsMatchRegisteredAssetTypes()
    {
        var inventory = AnnotatedTypes().ToArray();
        Assert.NotEmpty(inventory);

        foreach (var (wrapper, key) in inventory)
        {
            Assert.True(
                wrapper.IsClass
                    && !wrapper.IsAbstract
                    && !wrapper.ContainsGenericParameters
                    && typeof(Asset).IsAssignableFrom(wrapper),
                $"{wrapper.FullName} must be a concrete Asset."
            );
            // The engine names the type of a data asset, such as RenderTextureAsset, as its class is named.
            Assert.True(
                key == "Material" || key == wrapper.Name || CatalogId.IsMatch(key),
                $"{wrapper.FullName} has an invalid catalog key '{key}'."
            );
            string? registered = (string?)CatalogTypeNameAccessor.MakeGenericMethod(wrapper).Invoke(null, null);
            Assert.True(
                key == registered,
                $"{wrapper.FullName} declares catalog key '{key}' but its Assets slot contains "
                    + $"'{registered ?? "<null>"}'."
            );
        }
    }

    [Fact]
    public void ConcreteEngineAssetWrappersDeclareTheirCatalogKeys()
    {
        var annotated = AnnotatedTypes().Select(entry => entry.Wrapper).ToHashSet();
        var unannotated = typeof(Asset)
            .Assembly.GetTypes()
            .Where(type =>
                type.IsClass
                && !type.IsAbstract
                && !type.ContainsGenericParameters
                && typeof(Asset).IsAssignableFrom(type)
                && !typeof(AcaciaDataAsset).IsAssignableFrom(type)
                && !annotated.Contains(type)
            );
        Assert.Empty(unannotated);
    }

    [Fact]
    public void CatalogAnnotationsAreRequestsTheEngineAccepts()
    {
        if (!NativeFfiFixture.IsAvailable("asset-type-requests", "acacia_asset_type_compatible_ref"))
            return;

        // Unknown keys are rejected before the null asset id is examined.
        Assert.Equal(-1, RequestWithoutAsset("NotAnAssetType"));
        foreach (var (wrapper, key) in AnnotatedTypes())
        {
            int result = RequestWithoutAsset(key);
            Assert.True(
                result == int.MinValue,
                $"{wrapper.FullName} catalog key '{key}' returned {result} for a null asset id."
            );
        }
    }

    private static unsafe int RequestWithoutAsset(string requestedType)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(requestedType);
        fixed (byte* type = bytes)
            return NativeMethods.acacia_asset_type_compatible_ref(IntPtr.Zero, (IntPtr)type, bytes.Length);
    }
}
