using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TreeScriptAsset : Asset
{
}

public sealed class TreeScriptData : AcaciaDataAsset
{
}

// Speed and Title live in native storage across a reload, so the script's tree holds
// only the bare assets, the private one through an accessor. A data asset field is
// rejected on scripts (ACASER001), so the data asset below is read through the helper.
internal partial class TreeScriptRoot : AcaciaScript
{
#pragma warning disable CS0649 // Native-backed: the engine binds them, nothing here assigns them.
    public float Speed;
    public string Title = "";
#pragma warning restore CS0649
    public TreeScriptAsset? Icon;
    [SerializeField] private TreeScriptAsset? _backup;

    internal TreeScriptAsset? Backup
    {
        get => _backup;
        set => _backup = value;
    }
}

/// <summary>The value-tree root of a script: the fields a reload stores, read into the live instance.</summary>
public class TreeScriptRootTests
{
    private const string ScriptAssetId = "0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9";

    [Fact]
    public void Script_WritesTheFieldsTheReloadStores()
    {
        var script = new TreeScriptRoot
        {
            Icon = new TreeScriptAsset { Id = AssetId.Parse(ScriptAssetId) },
        };

        Dictionary<string, object> table = TreeSerializer.WriteTable(script);

        Assert.Equal(new[] { "Icon", "_backup" }, table.Keys.Order(StringComparer.Ordinal));
        Assert.Equal(ScriptAssetId, table["Icon"]);
        Assert.Equal(string.Empty, table["_backup"]);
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
            new Dictionary<string, object> { ["Icon"] = string.Empty, ["Removed"] = 3L },
            TreeLoadMode.Lenient);

        Assert.Same(script, target);
        Assert.Null(script.Icon);
        Assert.NotNull(script.Backup);
    }

    [Fact]
    public void LoadedAsset_ReturnsTheLoadedDataAssetItsIdNames()
    {
        Assets.RegisterDataAssetType<TreeScriptData>(nameof(TreeScriptData));
        var data = new TreeScriptData();
        DataBridge.CacheManaged(AssetId.New(), data);

        object value = TreeWriter.Of(AssetRef<TreeScriptData>.From(data.Id));

        Assert.Same(data, ScriptSerializer.LoadedAsset<TreeScriptData>(value));
    }

    [Fact]
    public void Script_AnAssetNoLoadedAssetHasReadsAsNull()
    {
        var script = new TreeScriptRoot { Backup = new TreeScriptAsset() };

        TreeSerializer.ReadInto(
            ref script,
            new Dictionary<string, object> { ["_backup"] = ScriptAssetId },
            TreeLoadMode.Lenient);

        Assert.Null(script.Backup);
    }

    [Fact]
    public void Script_LenientReadKeepsAFieldWithABadValue()
    {
        var icon = new TreeScriptAsset();
        var script = new TreeScriptRoot { Icon = icon };

        TreeSerializer.ReadInto(
            ref script,
            new Dictionary<string, object> { ["Icon"] = 7L },
            TreeLoadMode.Lenient);

        Assert.Same(icon, script.Icon);
    }
}
