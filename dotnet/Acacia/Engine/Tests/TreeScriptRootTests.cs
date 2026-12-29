using System.Diagnostics.CodeAnalysis;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>The value-tree root of a script: the fields a reload stores, read into the live instance.</summary>
public class TreeScriptRootTests
{
    private const string ScriptAssetId = "0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9";

    [Fact]
    public void Script_WritesTheFieldsTheReloadStores()
    {
        var script = new TreeScriptRoot { Icon = new TreeScriptAsset { Id = AssetId.Parse(ScriptAssetId) } };

        Dictionary<string, object> table = TreeSerializer.WriteTable(script);

        Assert.Equal(new[] { "backup", "icon" }, table.Keys.Order(StringComparer.Ordinal));
        Assert.Equal(ScriptAssetId, table["icon"]);
        Assert.Equal(string.Empty, table["backup"]);
    }

    [Fact]
    public void Script_ReadsIntoTheLiveInstance()
    {
        var script = new TreeScriptRoot
        {
            Icon = new TreeScriptAsset { Id = AssetId.Parse(ScriptAssetId) },
            Backup = new TreeScriptAsset(),
        };
        TreeScriptRoot target = script;

        TreeSerializer.ReadInto(
            ref target,
            new Dictionary<string, object> { ["icon"] = string.Empty, ["Removed"] = 3L },
            TreeLoadMode.Lenient
        );

        Assert.Same(script, target);
        Assert.Null(script.Icon);
        Assert.NotNull(script.Backup);
    }

    [Fact]
    public void LoadedAsset_ReturnsTheLoadedDataAssetItsIdNames()
    {
        DataAssetRegistration.RegisterDataAssetType<TreeScriptData>(nameof(TreeScriptData));
        var data = new TreeScriptData();
        DataBridge.CacheManaged(AssetId.New(), data);

        object value = TreeWriter.Of(AssetRef<TreeScriptData>.From(data.Id));

        Assert.Same(data, ScriptSerializer.LoadedAsset<TreeScriptData>(value));
    }

    [Fact]
    public void LoadedAsset_ReturnsNullForNonDataAssetsWithoutInvokingLoader()
    {
        AssetId catalogOnlyId = AssetId.New();
        AssetRef<CatalogOnlyStubAsset> catalogOnlyRef = AssetRef<CatalogOnlyStubAsset>.From(catalogOnlyId);
        var catalogOnlyLoader = new TrackingAssetLoader<CatalogOnlyStubAsset>(catalogOnlyId, instance: null);

        AssetId managedId = AssetId.New();
        AssetRef<ManagedStubAsset> managedRef = AssetRef<ManagedStubAsset>.From(managedId);
        var managedInstance = new ManagedStubAsset { Id = managedId };
        var managedLoader = new TrackingAssetLoader<ManagedStubAsset>(managedId, managedInstance);

        Assets.RegisterLoader(catalogOnlyLoader);
        Assets.RegisterLoader(managedLoader);
        try
        {
            Assert.True(Assets.TryGetLoaded(catalogOnlyRef, out AssetHandle<CatalogOnlyStubAsset>? catalogHandle));
            using (catalogHandle)
            {
                Assert.Throws<InvalidOperationException>(() => catalogHandle.Asset);
            }
            Assert.Equal(1, catalogOnlyLoader.TryGetLoadedCalls);

            Assert.Null(ScriptSerializer.LoadedAsset<CatalogOnlyStubAsset>(TreeWriter.Of(catalogOnlyRef)));
            Assert.Equal(1, catalogOnlyLoader.TryGetLoadedCalls);

            Assert.Null(ScriptSerializer.LoadedAsset<ManagedStubAsset>(TreeWriter.Of(managedRef)));
            Assert.Equal(0, managedLoader.TryGetLoadedCalls);
        }
        finally
        {
            Assets.UnregisterLoader<CatalogOnlyStubAsset>();
            Assets.UnregisterLoader<ManagedStubAsset>();
        }
    }

    private sealed class CatalogOnlyStubAsset : Asset { }

    private sealed class ManagedStubAsset : Asset { }

    private sealed class TrackingAssetLoader<T>(AssetId loadedId, T? instance) : IAssetLoader<T>
        where T : Asset
    {
        public int TryGetLoadedCalls { get; private set; }

        public AssetHandle<T> Load(AssetRef<T> asset) =>
            new(
                asset,
                handle: 0,
                instance,
                ownsHandle: false,
                state: () => AssetState.Loaded,
                progress: () => 1f
            );

        public bool TryGetLoaded(AssetRef<T> asset, [NotNullWhen(true)] out AssetHandle<T>? handle)
        {
            TryGetLoadedCalls++;
            if (asset.Id == loadedId)
            {
                handle = Load(asset);
                return true;
            }
            handle = null;
            return false;
        }
    }

    [Fact]
    public void Script_AnAssetNoLoadedAssetHasReadsAsNull()
    {
        var script = new TreeScriptRoot { Backup = new TreeScriptAsset() };

        TreeSerializer.ReadInto(
            ref script,
            new Dictionary<string, object> { ["backup"] = ScriptAssetId },
            TreeLoadMode.Lenient
        );

        Assert.Null(script.Backup);
    }

    [Fact]
    public void Script_LenientReadKeepsAFieldWithABadValue()
    {
        var icon = new TreeScriptAsset();
        var script = new TreeScriptRoot { Icon = icon };

        TreeSerializer.ReadInto(ref script, new Dictionary<string, object> { ["icon"] = 7L }, TreeLoadMode.Lenient);

        Assert.Same(icon, script.Icon);
    }
}
